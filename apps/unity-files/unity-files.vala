/*
 * Unity 7.8 Files — Native GTK3 + GIO File Manager
 * Classic Unity 7.5–7.8 UX with Global Menu / HUD support and Wayland/Mir readiness.
 */

using Gtk;
using Gdk;
using GLib;

namespace UnityFiles {

    private enum Col {
        ICON_LARGE = 0,
        ICON_SMALL,
        NAME,
        URI,
        SIZE_STR,
        SIZE_BYTES,
        TYPE_STR,
        MODIFIED_STR,
        MODIFIED_TS,
        IS_DIR,
        COUNT
    }

    public class FileManagerWindow : Gtk.ApplicationWindow {
        private File current_dir;
        private FileMonitor? dir_monitor = null;
        private GenericArray<File> back_stack = new GenericArray<File> ();
        private GenericArray<File> forward_stack = new GenericArray<File> ();

        private Gtk.ListStore store;
        private Gtk.TreeModelFilter filter_model;
        private Gtk.TreeModelSort sort_model;

        private Gtk.Stack view_stack;
        private Gtk.IconView icon_view;
        private Gtk.TreeView list_view;
        private Gtk.PlacesSidebar places;
        private Gtk.ListBox cloud_drives_list;
        private FileMonitor? accounts_monitor = null;
        private string accounts_cfg_path;

        private Gtk.Box pathbar_box;
        private Gtk.Entry location_entry;
        private Gtk.Stack location_stack;
        private Gtk.SearchBar search_bar;
        private Gtk.SearchEntry search_entry;
        private Gtk.Label status_label;

        private Gtk.ToolButton btn_back;
        private Gtk.ToolButton btn_forward;
        private Gtk.ToolButton btn_up;
        private Gtk.ToggleToolButton btn_search;
        private Gtk.RadioToolButton btn_icon_view;
        private Gtk.RadioToolButton btn_list_view;
        private Gtk.CheckMenuItem mi_show_hidden;

        private bool show_hidden = false;
        private bool list_mode = false;
        private int icon_size = 48;
        private string search_query = "";

        public FileManagerWindow (Gtk.Application app, File? initial_dir = null) {
            Object (application: app, title: "Files");
            set_default_size (960, 620);
            set_icon_name ("system-file-manager");

            var start = initial_dir ?? File.new_for_path (Environment.get_home_dir ());
            if (!start.query_exists ()) {
                start = File.new_for_path (Environment.get_home_dir ());
            }

            build_ui ();
            navigate_to (start, false);
        }

        private void build_ui () {
            var root_vbox = new Gtk.Box (Gtk.Orientation.VERTICAL, 0);
            add (root_vbox);

            /* Classic Unity 7 Global Menu Bar (exported automatically via appmenu-gtk-module & HUD) */
            var menubar = build_menubar ();
            root_vbox.pack_start (menubar, false, false, 0);

            /* Main Toolbar */
            var toolbar = build_toolbar ();
            root_vbox.pack_start (toolbar, false, false, 0);

            /* Collapsible Search Bar (Ctrl+F) */
            search_bar = new Gtk.SearchBar ();
            search_entry = new Gtk.SearchEntry ();
            search_entry.set_size_request (320, -1);
            search_entry.placeholder_text = "Filter files in current folder…";
            search_entry.search_changed.connect (() => {
                search_query = search_entry.get_text ().strip ().down ();
                filter_model.refilter ();
                update_status ();
            });
            search_entry.key_press_event.connect ((ev) => {
                if (ev.keyval == Gdk.Key.Escape) {
                    toggle_search (false);
                    return true;
                }
                return false;
            });
            search_bar.add (search_entry);
            search_bar.connect_entry (search_entry);
            root_vbox.pack_start (search_bar, false, false, 0);

            /* Paned: Places + Cloud/Account Drives Sidebar + Content View */
            var paned = new Gtk.Paned (Gtk.Orientation.HORIZONTAL);
            paned.position = 215;
            root_vbox.pack_start (paned, true, true, 0);

            var sidebar_box = new Gtk.Box (Gtk.Orientation.VERTICAL, 0);

            places = new Gtk.PlacesSidebar ();
            places.open_flags = Gtk.PlacesOpenFlags.NORMAL | Gtk.PlacesOpenFlags.NEW_WINDOW;
            places.show_desktop = true;
            places.show_trash = true;
            places.show_other_locations = true;
            places.open_location.connect ((location, flags) => {
                if ((flags & Gtk.PlacesOpenFlags.NEW_WINDOW) != 0) {
                    var win = new FileManagerWindow (application, location);
                    win.show_all ();
                } else {
                    navigate_to (location, true);
                }
            });
            sidebar_box.pack_start (places, true, true, 0);

            /* Online Accounts & Cloud Drives (synced live with System Settings -> Online Accounts) */
            sidebar_box.pack_start (new Gtk.Separator (Gtk.Orientation.HORIZONTAL), false, false, 0);
            var cloud_hdr = new Gtk.Box (Gtk.Orientation.HORIZONTAL, 4);
            cloud_hdr.margin_start = 8;
            cloud_hdr.margin_end = 6;
            cloud_hdr.margin_top = 6;
            cloud_hdr.margin_bottom = 2;
            var clbl = new Gtk.Label (null);
            clbl.set_markup ("<span size='small' weight='bold'>Cloud &amp; Account Drives</span>");
            clbl.halign = Gtk.Align.START;
            cloud_hdr.pack_start (clbl, true, true, 0);
            var btn_add_acc = new Gtk.Button.from_icon_name ("list-add-symbolic", Gtk.IconSize.MENU);
            btn_add_acc.relief = Gtk.ReliefStyle.NONE;
            btn_add_acc.tooltip_text = "Manage Online Accounts & Cloud Drives";
            btn_add_acc.clicked.connect (() => spawn_app ({ "/opt/unity-7.8/bin/unity-control-center", "online-accounts" }));
            cloud_hdr.pack_end (btn_add_acc, false, false, 0);
            sidebar_box.pack_start (cloud_hdr, false, false, 0);

            cloud_drives_list = new Gtk.ListBox ();
            cloud_drives_list.selection_mode = Gtk.SelectionMode.SINGLE;
            cloud_drives_list.row_activated.connect ((row) => {
                string? uri = row.get_data<string> ("drive-uri");
                if (uri != null && uri.length > 0) open_remote_drive (uri);
            });
            var sw_cloud = new Gtk.ScrolledWindow (null, null);
            sw_cloud.set_policy (Gtk.PolicyType.NEVER, Gtk.PolicyType.AUTOMATIC);
            sw_cloud.set_size_request (-1, 110);
            sw_cloud.add (cloud_drives_list);
            sidebar_box.pack_start (sw_cloud, false, false, 0);

            accounts_cfg_path = GLib.Path.build_filename (Environment.get_user_config_dir (), "unity-7.8", "online-accounts.ini");
            reload_cloud_drives ();
            setup_accounts_monitor ();

            paned.pack1 (sidebar_box, false, false);

            /* Model */
            store = new Gtk.ListStore (
                Col.COUNT,
                typeof (Gdk.Pixbuf), /* ICON_LARGE */
                typeof (Gdk.Pixbuf), /* ICON_SMALL */
                typeof (string),     /* NAME */
                typeof (string),     /* URI */
                typeof (string),     /* SIZE_STR */
                typeof (int64),      /* SIZE_BYTES */
                typeof (string),     /* TYPE_STR */
                typeof (string),     /* MODIFIED_STR */
                typeof (int64),      /* MODIFIED_TS */
                typeof (bool)        /* IS_DIR */
            );

            filter_model = new Gtk.TreeModelFilter (store, null);
            filter_model.set_visible_func (filter_row_func);

            sort_model = new Gtk.TreeModelSort.with_model (filter_model);
            sort_model.set_sort_func (Col.NAME, (model, a, b) => {
                bool da, db;
                string na, nb;
                model.get (a, Col.IS_DIR, out da, Col.NAME, out na);
                model.get (b, Col.IS_DIR, out db, Col.NAME, out nb);
                if (da != db) return da ? -1 : 1;
                return na.collate (nb);
            });
            sort_model.set_sort_column_id (Col.NAME, Gtk.SortType.ASCENDING);

            view_stack = new Gtk.Stack ();
            view_stack.transition_type = Gtk.StackTransitionType.CROSSFADE;
            view_stack.transition_duration = 100;

            /* Icon View */
            icon_view = new Gtk.IconView.with_model (sort_model);
            icon_view.pixbuf_column = Col.ICON_LARGE;
            icon_view.text_column = Col.NAME;
            icon_view.selection_mode = Gtk.SelectionMode.MULTIPLE;
            icon_view.item_width = 104;
            icon_view.column_spacing = 10;
            icon_view.row_spacing = 8;
            icon_view.margin = 8;
            icon_view.item_activated.connect ((path) => {
                open_tree_path (path);
            });
            icon_view.selection_changed.connect (() => update_status ());
            icon_view.button_press_event.connect (on_icon_view_button_press);

            var sw_icon = new Gtk.ScrolledWindow (null, null);
            sw_icon.set_policy (Gtk.PolicyType.AUTOMATIC, Gtk.PolicyType.AUTOMATIC);
            sw_icon.add (icon_view);
            view_stack.add_named (sw_icon, "icon");

            /* List View */
            list_view = new Gtk.TreeView.with_model (sort_model);
            list_view.get_selection ().set_mode (Gtk.SelectionMode.MULTIPLE);
            list_view.headers_visible = true;
            list_view.rubber_banding = true;

            var col_name = new Gtk.TreeViewColumn ();
            col_name.title = "Name";
            col_name.resizable = true;
            col_name.expand = true;
            col_name.sort_column_id = Col.NAME;
            var r_pix = new Gtk.CellRendererPixbuf ();
            var r_txt = new Gtk.CellRendererText ();
            r_txt.ellipsize = Pango.EllipsizeMode.END;
            col_name.pack_start (r_pix, false);
            col_name.pack_start (r_txt, true);
            col_name.add_attribute (r_pix, "pixbuf", Col.ICON_SMALL);
            col_name.add_attribute (r_txt, "text", Col.NAME);
            list_view.append_column (col_name);

            var col_size = new Gtk.TreeViewColumn.with_attributes ("Size", new Gtk.CellRendererText (), "text", Col.SIZE_STR);
            col_size.resizable = true;
            col_size.sort_column_id = Col.SIZE_BYTES;
            list_view.append_column (col_size);

            var col_type = new Gtk.TreeViewColumn.with_attributes ("Type", new Gtk.CellRendererText (), "text", Col.TYPE_STR);
            col_type.resizable = true;
            col_type.sort_column_id = Col.TYPE_STR;
            list_view.append_column (col_type);

            var col_mod = new Gtk.TreeViewColumn.with_attributes ("Modified", new Gtk.CellRendererText (), "text", Col.MODIFIED_STR);
            col_mod.resizable = true;
            col_mod.sort_column_id = Col.MODIFIED_TS;
            list_view.append_column (col_mod);

            list_view.row_activated.connect ((path, col) => {
                open_tree_path (path);
            });
            list_view.get_selection ().changed.connect (() => update_status ());
            list_view.button_press_event.connect (on_list_view_button_press);

            var sw_list = new Gtk.ScrolledWindow (null, null);
            sw_list.set_policy (Gtk.PolicyType.AUTOMATIC, Gtk.PolicyType.AUTOMATIC);
            sw_list.add (list_view);
            view_stack.add_named (sw_list, "list");

            paned.pack2 (view_stack, true, true);

            /* Status Bar */
            var status_box = new Gtk.Box (Gtk.Orientation.HORIZONTAL, 8);
            status_box.margin_start = 10;
            status_box.margin_end = 10;
            status_box.margin_top = 3;
            status_box.margin_bottom = 3;
            status_label = new Gtk.Label ("");
            status_label.halign = Gtk.Align.START;
            status_label.get_style_context ().add_class ("dim-label");
            status_box.pack_start (status_label, true, true, 0);
            root_vbox.pack_start (new Gtk.Separator (Gtk.Orientation.HORIZONTAL), false, false, 0);
            root_vbox.pack_start (status_box, false, false, 0);

            /* Keyboard shortcuts */
            key_press_event.connect (on_key_press);
        }

        private Gtk.MenuBar build_menubar () {
            var mb = new Gtk.MenuBar ();
            var accel = new Gtk.AccelGroup ();
            add_accel_group (accel);

            /* File */
            var m_file = new Gtk.Menu ();
            var mi_file = new Gtk.MenuItem.with_mnemonic ("_File");
            mi_file.set_submenu (m_file);

            add_menu_item (m_file, "_New Window", accel, Gdk.Key.n, Gdk.ModifierType.CONTROL_MASK, () => {
                var w = new FileManagerWindow (application, current_dir);
                w.show_all ();
            });
            add_menu_item (m_file, "New _Folder…", accel, Gdk.Key.N, Gdk.ModifierType.CONTROL_MASK | Gdk.ModifierType.SHIFT_MASK, () => {
                action_new_folder ();
            });
            add_menu_item (m_file, "New _Document…", null, 0, 0, () => {
                action_new_document ();
            });
            m_file.append (new Gtk.SeparatorMenuItem ());
            add_menu_item (m_file, "Connect to _Server…", accel, Gdk.Key.k, Gdk.ModifierType.CONTROL_MASK, () => {
                action_connect_server ();
            });
            add_menu_item (m_file, "_Online Accounts…", null, 0, 0, () => {
                spawn_app ({ "/opt/unity-7.8/bin/unity-control-center", "online-accounts" });
            });
            add_menu_item (m_file, "Open in _Terminal", null, 0, 0, () => {
                open_in_terminal (current_dir);
            });
            add_menu_item (m_file, "_Properties", accel, Gdk.Key.Return, Gdk.ModifierType.MOD1_MASK, () => {
                action_properties ();
            });
            m_file.append (new Gtk.SeparatorMenuItem ());
            add_menu_item (m_file, "_Close", accel, Gdk.Key.w, Gdk.ModifierType.CONTROL_MASK, () => {
                close ();
            });
            mb.append (mi_file);

            /* Edit */
            var m_edit = new Gtk.Menu ();
            var mi_edit = new Gtk.MenuItem.with_mnemonic ("_Edit");
            mi_edit.set_submenu (m_edit);

            add_menu_item (m_edit, "Cu_t", accel, Gdk.Key.x, Gdk.ModifierType.CONTROL_MASK, () => action_clipboard_copy (true));
            add_menu_item (m_edit, "_Copy", accel, Gdk.Key.c, Gdk.ModifierType.CONTROL_MASK, () => action_clipboard_copy (false));
            add_menu_item (m_edit, "_Paste", accel, Gdk.Key.v, Gdk.ModifierType.CONTROL_MASK, () => action_paste ());
            m_edit.append (new Gtk.SeparatorMenuItem ());
            add_menu_item (m_edit, "Select _All", accel, Gdk.Key.a, Gdk.ModifierType.CONTROL_MASK, () => action_select_all ());
            add_menu_item (m_edit, "_Rename…", accel, Gdk.Key.F2, 0, () => action_rename ());
            add_menu_item (m_edit, "Move to _Trash", null, 0, 0, () => action_trash (false));
            add_menu_item (m_edit, "_Empty Trash", null, 0, 0, () => action_empty_trash ());
            mb.append (mi_edit);

            /* View */
            var m_view = new Gtk.Menu ();
            var mi_view = new Gtk.MenuItem.with_mnemonic ("_View");
            mi_view.set_submenu (m_view);

            add_menu_item (m_view, "_Icon View", accel, Gdk.Key.@1, Gdk.ModifierType.CONTROL_MASK, () => set_list_mode (false));
            add_menu_item (m_view, "_List View", accel, Gdk.Key.@2, Gdk.ModifierType.CONTROL_MASK, () => set_list_mode (true));
            m_view.append (new Gtk.SeparatorMenuItem ());
            mi_show_hidden = new Gtk.CheckMenuItem.with_mnemonic ("Show _Hidden Files");
            mi_show_hidden.add_accelerator ("activate", accel, Gdk.Key.h, Gdk.ModifierType.CONTROL_MASK, Gtk.AccelFlags.VISIBLE);
            mi_show_hidden.toggled.connect (() => {
                show_hidden = mi_show_hidden.active;
                filter_model.refilter ();
                update_status ();
            });
            m_view.append (mi_show_hidden);
            m_view.append (new Gtk.SeparatorMenuItem ());
            add_menu_item (m_view, "Zoom _In", accel, Gdk.Key.plus, Gdk.ModifierType.CONTROL_MASK, () => adjust_zoom (16));
            add_menu_item (m_view, "Zoom _Out", accel, Gdk.Key.minus, Gdk.ModifierType.CONTROL_MASK, () => adjust_zoom (-16));
            add_menu_item (m_view, "_Reload", accel, Gdk.Key.r, Gdk.ModifierType.CONTROL_MASK, () => reload_directory ());
            mb.append (mi_view);

            /* Go */
            var m_go = new Gtk.Menu ();
            var mi_go = new Gtk.MenuItem.with_mnemonic ("_Go");
            mi_go.set_submenu (m_go);

            add_menu_item (m_go, "_Back", accel, Gdk.Key.Left, Gdk.ModifierType.MOD1_MASK, () => go_back ());
            add_menu_item (m_go, "_Forward", accel, Gdk.Key.Right, Gdk.ModifierType.MOD1_MASK, () => go_forward ());
            add_menu_item (m_go, "Open _Parent", accel, Gdk.Key.Up, Gdk.ModifierType.MOD1_MASK, () => go_up ());
            m_go.append (new Gtk.SeparatorMenuItem ());
            add_menu_item (m_go, "_Home", accel, Gdk.Key.Home, Gdk.ModifierType.MOD1_MASK, () => {
                navigate_to (File.new_for_path (Environment.get_home_dir ()), true);
            });
            add_menu_item (m_go, "_Desktop", null, 0, 0, () => navigate_special (UserDirectory.DESKTOP));
            add_menu_item (m_go, "Docu_ments", null, 0, 0, () => navigate_special (UserDirectory.DOCUMENTS));
            add_menu_item (m_go, "Do_wnloads", null, 0, 0, () => navigate_special (UserDirectory.DOWNLOAD));
            add_menu_item (m_go, "_Trash", null, 0, 0, () => navigate_to (File.new_for_uri ("trash:///"), true));
            m_go.append (new Gtk.SeparatorMenuItem ());
            add_menu_item (m_go, "Enter _Location…", accel, Gdk.Key.l, Gdk.ModifierType.CONTROL_MASK, () => show_location_entry ());
            mb.append (mi_go);

            /* Help */
            var m_help = new Gtk.Menu ();
            var mi_help = new Gtk.MenuItem.with_mnemonic ("_Help");
            mi_help.set_submenu (m_help);
            add_menu_item (m_help, "_About Files", null, 0, 0, () => show_about ());
            mb.append (mi_help);

            return mb;
        }

        private delegate void MenuCb ();

        private void add_menu_item (Gtk.Menu menu, string label, Gtk.AccelGroup? accel, uint key, Gdk.ModifierType mods, owned MenuCb cb) {
            var mi = new Gtk.MenuItem.with_mnemonic (label);
            if (accel != null && key != 0) {
                mi.add_accelerator ("activate", accel, key, mods, Gtk.AccelFlags.VISIBLE);
            }
            mi.activate.connect (() => cb ());
            menu.append (mi);
        }

        private Gtk.Toolbar build_toolbar () {
            var tb = new Gtk.Toolbar ();
            tb.get_style_context ().add_class (Gtk.STYLE_CLASS_PRIMARY_TOOLBAR);
            tb.set_icon_size (Gtk.IconSize.SMALL_TOOLBAR);

            btn_back = new Gtk.ToolButton (new Gtk.Image.from_icon_name ("go-previous-symbolic", Gtk.IconSize.SMALL_TOOLBAR), "Back");
            btn_back.tooltip_text = "Go Back (Alt+Left)";
            btn_back.clicked.connect (() => go_back ());
            tb.insert (btn_back, -1);

            btn_forward = new Gtk.ToolButton (new Gtk.Image.from_icon_name ("go-next-symbolic", Gtk.IconSize.SMALL_TOOLBAR), "Forward");
            btn_forward.tooltip_text = "Go Forward (Alt+Right)";
            btn_forward.clicked.connect (() => go_forward ());
            tb.insert (btn_forward, -1);

            btn_up = new Gtk.ToolButton (new Gtk.Image.from_icon_name ("go-up-symbolic", Gtk.IconSize.SMALL_TOOLBAR), "Up");
            btn_up.tooltip_text = "Parent Folder (Alt+Up)";
            btn_up.clicked.connect (() => go_up ());
            tb.insert (btn_up, -1);

            /* Breadcrumb Path Bar / Location Entry */
            location_stack = new Gtk.Stack ();
            pathbar_box = new Gtk.Box (Gtk.Orientation.HORIZONTAL, 0);
            pathbar_box.get_style_context ().add_class ("linked");
            var sw_path = new Gtk.ScrolledWindow (null, null);
            sw_path.set_policy (Gtk.PolicyType.AUTOMATIC, Gtk.PolicyType.NEVER);
            sw_path.add (pathbar_box);
            location_stack.add_named (sw_path, "pathbar");

            location_entry = new Gtk.Entry ();
            location_entry.activate.connect (() => {
                string txt = location_entry.get_text ().strip ();
                if (txt.has_prefix ("~")) {
                    txt = Environment.get_home_dir () + txt.substring (1);
                }
                File target = txt.contains ("://") ? File.new_for_uri (txt) : File.new_for_path (txt);
                if (target.query_exists ()) {
                    navigate_to (target, true);
                }
                location_stack.set_visible_child_name ("pathbar");
            });
            location_entry.key_press_event.connect ((ev) => {
                if (ev.keyval == Gdk.Key.Escape) {
                    location_stack.set_visible_child_name ("pathbar");
                    return true;
                }
                return false;
            });
            location_stack.add_named (location_entry, "entry");

            var ti_loc = new Gtk.ToolItem ();
            ti_loc.set_expand (true);
            ti_loc.margin_start = 6;
            ti_loc.margin_end = 6;
            ti_loc.add (location_stack);
            tb.insert (ti_loc, -1);

            btn_search = new Gtk.ToggleToolButton ();
            btn_search.icon_widget = new Gtk.Image.from_icon_name ("edit-find-symbolic", Gtk.IconSize.SMALL_TOOLBAR);
            btn_search.tooltip_text = "Filter Files (Ctrl+F)";
            btn_search.toggled.connect (() => {
                search_bar.search_mode_enabled = btn_search.active;
                if (btn_search.active) {
                    search_entry.grab_focus ();
                } else {
                    search_entry.set_text ("");
                }
            });
            tb.insert (btn_search, -1);

            btn_icon_view = new Gtk.RadioToolButton (null);
            btn_icon_view.icon_widget = new Gtk.Image.from_icon_name ("view-grid-symbolic", Gtk.IconSize.SMALL_TOOLBAR);
            btn_icon_view.tooltip_text = "Icon View (Ctrl+1)";
            btn_icon_view.active = true;
            btn_icon_view.toggled.connect (() => {
                if (btn_icon_view.active) set_list_mode (false);
            });
            tb.insert (btn_icon_view, -1);

            btn_list_view = new Gtk.RadioToolButton.from_widget (btn_icon_view);
            btn_list_view.icon_widget = new Gtk.Image.from_icon_name ("view-list-symbolic", Gtk.IconSize.SMALL_TOOLBAR);
            btn_list_view.tooltip_text = "List View (Ctrl+2)";
            btn_list_view.toggled.connect (() => {
                if (btn_list_view.active) set_list_mode (true);
            });
            tb.insert (btn_list_view, -1);

            return tb;
        }

        private void toggle_search (bool active) {
            btn_search.active = active;
            search_bar.search_mode_enabled = active;
            if (active) {
                search_entry.grab_focus ();
            } else {
                search_entry.set_text ("");
            }
        }

        private void show_location_entry () {
            location_entry.set_text (current_dir.get_path () ?? current_dir.get_uri ());
            location_stack.set_visible_child_name ("entry");
            location_entry.grab_focus ();
            location_entry.select_region (0, -1);
        }

        private void set_list_mode (bool is_list) {
            list_mode = is_list;
            view_stack.set_visible_child_name (is_list ? "list" : "icon");
            if (is_list && !btn_list_view.active) btn_list_view.active = true;
            if (!is_list && !btn_icon_view.active) btn_icon_view.active = true;
        }

        private void adjust_zoom (int delta) {
            icon_size = (icon_size + delta).clamp (32, 96);
            icon_view.item_width = icon_size + 56;
            reload_directory ();
        }

        private void navigate_special (UserDirectory dir) {
            var p = Environment.get_user_special_dir (dir);
            if (p != null) navigate_to (File.new_for_path (p), true);
        }

        public void navigate_to (File dir, bool push_history) {
            if (push_history && current_dir != null && !current_dir.equal (dir)) {
                back_stack.add (current_dir);
                forward_stack.remove_range (0, forward_stack.length);
            }
            current_dir = dir;
            places.set_location (dir);
            update_nav_buttons ();
            rebuild_pathbar ();
            setup_monitor ();
            reload_directory ();

            var basename = dir.get_basename () ?? dir.get_uri ();
            if (dir.get_uri () == "trash:///") basename = "Trash";
            else if (dir.get_path () == Environment.get_home_dir ()) basename = "Home";
            title = @"$basename — Files";
        }

        private void update_nav_buttons () {
            btn_back.sensitive = back_stack.length > 0;
            btn_forward.sensitive = forward_stack.length > 0;
            btn_up.sensitive = current_dir != null && current_dir.get_parent () != null;
        }

        private void go_back () {
            if (back_stack.length == 0) return;
            var prev = back_stack[back_stack.length - 1];
            back_stack.remove_index (back_stack.length - 1);
            forward_stack.add (current_dir);
            navigate_to (prev, false);
        }

        private void go_forward () {
            if (forward_stack.length == 0) return;
            var next = forward_stack[forward_stack.length - 1];
            forward_stack.remove_index (forward_stack.length - 1);
            back_stack.add (current_dir);
            navigate_to (next, false);
        }

        private void go_up () {
            var parent = current_dir.get_parent ();
            if (parent != null) navigate_to (parent, true);
        }

        private void rebuild_pathbar () {
            foreach (var w in pathbar_box.get_children ()) {
                pathbar_box.remove (w);
            }

            if (current_dir.get_uri ().has_prefix ("trash://")) {
                var btn = new Gtk.Button.with_label ("Trash");
                btn.clicked.connect (() => navigate_to (File.new_for_uri ("trash:///"), true));
                pathbar_box.pack_start (btn, false, false, 0);
                pathbar_box.show_all ();
                return;
            }

            var chain = new GenericArray<File> ();
            File? f = current_dir;
            while (f != null) {
                chain.add (f);
                f = f.get_parent ();
            }

            for (int i = (int) chain.length - 1; i >= 0; i--) {
                var seg = chain[i];
                string label;
                if (seg.get_path () == "/") label = "/";
                else if (seg.get_path () == Environment.get_home_dir ()) label = "Home";
                else label = seg.get_basename () ?? seg.get_uri ();

                var btn = new Gtk.Button.with_label (label);
                if (i == 0) btn.get_style_context ().add_class ("suggested-action");
                btn.clicked.connect (() => navigate_to (seg, true));
                pathbar_box.pack_start (btn, false, false, 0);
            }
            pathbar_box.show_all ();
        }

        private void setup_monitor () {
            if (dir_monitor != null) {
                dir_monitor.cancel ();
                dir_monitor = null;
            }
            try {
                dir_monitor = current_dir.monitor_directory (FileMonitorFlags.NONE, null);
                dir_monitor.changed.connect ((f, other, ev) => {
                    if (ev == FileMonitorEvent.CREATED || ev == FileMonitorEvent.DELETED ||
                        ev == FileMonitorEvent.MOVED_IN || ev == FileMonitorEvent.MOVED_OUT ||
                        ev == FileMonitorEvent.RENAMED) {
                        reload_directory ();
                    }
                });
            } catch (Error e) {
                /* Virtual locations like trash:/// may not support standard monitors */
            }
        }

        private bool filter_row_func (Gtk.TreeModel model, Gtk.TreeIter iter) {
            string? name;
            model.get (iter, Col.NAME, out name);
            if (name == null) return false;
            if (!show_hidden && name.has_prefix (".")) return false;
            if (search_query.length > 0 && !name.down ().contains (search_query)) return false;
            return true;
        }

        private Gdk.Pixbuf load_file_icon (FileInfo info, File child, int size) {
            var theme = Gtk.IconTheme.get_default ();
            string? ctype = info.get_content_type ();
            string? path = child.get_path ();

            /* Live image thumbnail for icon view */
            if (size >= 32 && path != null && ctype != null && ctype.has_prefix ("image/") && info.get_size () < 12 * 1024 * 1024) {
                try {
                    return new Gdk.Pixbuf.from_file_at_scale (path, size, size, true);
                } catch (Error e) {
                    /* fallback to icon */
                }
            }

            Icon? icon = info.get_icon ();
            if (icon != null) {
                var info_icon = theme.lookup_by_gicon (icon, size, Gtk.IconLookupFlags.FORCE_SIZE);
                if (info_icon != null) {
                    try {
                        return info_icon.load_icon ();
                    } catch (Error e) {}
                }
            }
            try {
                return theme.load_icon (info.get_file_type () == FileType.DIRECTORY ? "folder" : "text-x-generic", size, Gtk.IconLookupFlags.FORCE_SIZE);
            } catch (Error e) {
                return new Gdk.Pixbuf (Gdk.Colorspace.RGB, true, 8, size, size);
            }
        }

        private void reload_directory () {
            store.clear ();
            const string ATTRS = "standard::name,standard::display-name,standard::type,standard::size,standard::icon,standard::content-type,time::modified";

            try {
                var enumerator = current_dir.enumerate_children (ATTRS, FileQueryInfoFlags.NONE, null);
                FileInfo? info;
                while ((info = enumerator.next_file (null)) != null) {
                    var child = current_dir.get_child (info.get_name ());
                    bool is_dir = info.get_file_type () == FileType.DIRECTORY;
                    int64 sz = info.get_size ();
                    string sz_str = is_dir ? "Folder" : format_size ((uint64) sz);
                    string ctype = info.get_content_type () ?? "application/octet-stream";
                    string type_desc = is_dir ? "Folder" : ContentType.get_description (ctype);

                    var dt = info.get_modification_date_time ();
                    int64 ts = dt != null ? dt.to_unix () : 0;
                    string mod_str = dt != null ? dt.to_local ().format ("%Y-%m-%d %H:%M") : "";

                    var px_lg = load_file_icon (info, child, icon_size);
                    var px_sm = load_file_icon (info, child, 20);

                    Gtk.TreeIter iter;
                    store.append (out iter);
                    store.set (
                        iter,
                        Col.ICON_LARGE, px_lg,
                        Col.ICON_SMALL, px_sm,
                        Col.NAME, info.get_display_name (),
                        Col.URI, child.get_uri (),
                        Col.SIZE_STR, sz_str,
                        Col.SIZE_BYTES, sz,
                        Col.TYPE_STR, type_desc,
                        Col.MODIFIED_STR, mod_str,
                        Col.MODIFIED_TS, ts,
                        Col.IS_DIR, is_dir
                    );
                }
            } catch (Error e) {
                status_label.label = @"Cannot read folder: $(e.message)";
                return;
            }
            update_status ();
        }

        private GenericArray<File> get_selected_files () {
            var res = new GenericArray<File> ();
            if (list_mode) {
                Gtk.TreeModel m;
                var paths = list_view.get_selection ().get_selected_rows (out m);
                foreach (var p in paths) {
                    Gtk.TreeIter it;
                    if (m.get_iter (out it, p)) {
                        string uri;
                        m.get (it, Col.URI, out uri);
                        res.add (File.new_for_uri (uri));
                    }
                }
            } else {
                var paths = icon_view.get_selected_items ();
                foreach (var p in paths) {
                    Gtk.TreeIter it;
                    if (sort_model.get_iter (out it, p)) {
                        string uri;
                        sort_model.get (it, Col.URI, out uri);
                        res.add (File.new_for_uri (uri));
                    }
                }
            }
            return res;
        }

        private void setup_accounts_monitor () {
            string dir = GLib.Path.get_dirname (accounts_cfg_path);
            DirUtils.create_with_parents (dir, 0755);
            try {
                accounts_monitor = File.new_for_path (dir).monitor_directory (FileMonitorFlags.NONE, null);
                accounts_monitor.changed.connect ((f, other, ev) => {
                    if (f.get_path () == accounts_cfg_path) reload_cloud_drives ();
                });
            } catch (Error e) {}
        }

        private void reload_cloud_drives () {
            foreach (var w in cloud_drives_list.get_children ()) cloud_drives_list.remove (w);
            if (!FileUtils.test (accounts_cfg_path, FileTest.IS_REGULAR)) {
                var hint = new Gtk.Label ("No accounts connected");
                hint.get_style_context ().add_class ("dim-label");
                hint.margin = 6;
                hint.halign = Gtk.Align.START;
                var r = new Gtk.ListBoxRow ();
                r.selectable = false;
                r.activatable = false;
                r.add (hint);
                cloud_drives_list.add (r);
                cloud_drives_list.show_all ();
                return;
            }
            var kf = new KeyFile ();
            try {
                kf.load_from_file (accounts_cfg_path, KeyFileFlags.NONE);
                int added = 0;
                foreach (var grp in kf.get_groups ()) {
                    bool en = true;
                    try { en = kf.get_boolean (grp, "FilesEnabled"); } catch (Error e) {}
                    if (!en) continue;
                    string name = grp;
                    string uri = "";
                    try { name = kf.get_string (grp, "Name"); } catch (Error e) {}
                    try { uri = kf.get_string (grp, "Uri"); } catch (Error e) {}
                    if (uri.length == 0) continue;

                    var row = new Gtk.ListBoxRow ();
                    row.set_data<string> ("drive-uri", uri);
                    var hb = new Gtk.Box (Gtk.Orientation.HORIZONTAL, 6);
                    hb.margin_start = 8;
                    hb.margin_end = 6;
                    hb.margin_top = 4;
                    hb.margin_bottom = 4;
                    hb.pack_start (new Gtk.Image.from_icon_name ("folder-remote", Gtk.IconSize.MENU), false, false, 0);
                    var lbl = new Gtk.Label (name);
                    lbl.halign = Gtk.Align.START;
                    lbl.ellipsize = Pango.EllipsizeMode.END;
                    hb.pack_start (lbl, true, true, 0);
                    row.add (hb);
                    cloud_drives_list.add (row);
                    added++;
                }
                if (added == 0) {
                    var hint = new Gtk.Label ("Click + to add Cloud Drive");
                    hint.get_style_context ().add_class ("dim-label");
                    hint.margin = 6;
                    var r = new Gtk.ListBoxRow ();
                    r.selectable = false;
                    r.add (hint);
                    cloud_drives_list.add (r);
                }
            } catch (Error e) {}
            cloud_drives_list.show_all ();
        }

        private void open_remote_drive (string uri) {
            status_label.label = @"Connecting to $uri…";
            var f = File.new_for_uri (uri);
            if (!f.query_exists ()) {
                var mo = new Gtk.MountOperation (this);
                f.mount_enclosing_volume.begin (MountMountFlags.NONE, mo, null, (obj, res) => {
                    try {
                        f.mount_enclosing_volume.end (res);
                        navigate_to (f, true);
                    } catch (Error e) {
                        if (e is IOError.ALREADY_MOUNTED) {
                            navigate_to (f, true);
                        } else {
                            show_error ("Unable to Mount Account Drive", e.message);
                        }
                    }
                });
            } else {
                navigate_to (f, true);
            }
        }

        private void action_connect_server () {
            string? uri = prompt_text ("Connect to Server",
                "Server URI (davs://, sftp://, smb://, onedrive://, google-drive://, ftp://):",
                "davs://");
            if (uri != null && uri.strip ().length > 0) {
                open_remote_drive (uri.strip ());
            }
        }

        private bool is_media_file (File f) {
            string name = (f.get_basename () ?? "").down ();
            return name.has_suffix (".mp4") || name.has_suffix (".mkv") ||
                   name.has_suffix (".webm") || name.has_suffix (".avi") ||
                   name.has_suffix (".mov") || name.has_suffix (".m4v") ||
                   name.has_suffix (".mp3") || name.has_suffix (".flac") ||
                   name.has_suffix (".ogg") || name.has_suffix (".wav") ||
                   name.has_suffix (".m4a") || name.has_suffix (".opus") ||
                   name.has_suffix (".aac");
        }

        private bool is_archive_file (File f) {
            string name = (f.get_basename () ?? "").down ();
            return name.has_suffix (".zip") || name.has_suffix (".tar") ||
                   name.has_suffix (".tar.gz") || name.has_suffix (".tgz") ||
                   name.has_suffix (".tar.bz2") || name.has_suffix (".tar.xz") ||
                   name.has_suffix (".tar.zst") || name.has_suffix (".7z") || name.has_suffix (".rar");
        }

        private void spawn_app (string[] argv) {
            try {
                Process.spawn_async (current_dir.get_path () ?? Environment.get_home_dir (),
                    argv, Environ.get (), SpawnFlags.SEARCH_PATH, null, null);
            } catch (Error e) {
                show_error ("Launch Failed", e.message);
            }
        }

        private void open_file_smart (File f) {
            string? p = f.get_path ();
            if (p != null && is_archive_file (f)) {
                spawn_app ({ "/opt/unity-7.8/bin/unity-archiver", p });
                return;
            }
            if (p != null && is_media_file (f)) {
                spawn_app ({ "/opt/unity-7.8/bin/unity-media-player", p });
                return;
            }
            try {
                var info = f.query_info ("standard::type,standard::content-type", FileQueryInfoFlags.NONE, null);
                if (info.get_file_type () == FileType.DIRECTORY) {
                    navigate_to (f, true);
                    return;
                }
                string ctype = info.get_content_type () ?? "";
                if (p != null && ctype.has_prefix ("text/")) {
                    spawn_app ({ "/opt/unity-7.8/bin/unity-notes", p });
                    return;
                }
            } catch (Error e) {}
            try {
                AppInfo.launch_default_for_uri (f.get_uri (), null);
            } catch (Error e) {
                show_error ("Unable to Open File", e.message);
            }
        }

        private void open_tree_path (Gtk.TreePath path) {
            Gtk.TreeIter iter;
            if (!sort_model.get_iter (out iter, path)) return;
            string uri;
            bool is_dir;
            sort_model.get (iter, Col.URI, out uri, Col.IS_DIR, out is_dir);
            var f = File.new_for_uri (uri);
            if (is_dir) {
                navigate_to (f, true);
            } else {
                open_file_smart (f);
            }
        }

        private void update_status () {
            int total = sort_model.iter_n_children (null);
            var sel = get_selected_files ();
            string free_str = "";
            try {
                var fs = current_dir.query_filesystem_info ("filesystem::free", null);
                if (fs.has_attribute ("filesystem::free")) {
                    free_str = @"  •  Free space: $(format_size (fs.get_attribute_uint64 ("filesystem::free")))";
                }
            } catch (Error e) {}

            if (sel.length > 0) {
                status_label.label = @"$(sel.length) of $total items selected$free_str";
            } else {
                status_label.label = @"$total items$free_str";
            }
        }

        private bool on_icon_view_button_press (Gdk.EventButton ev) {
            if (ev.button == 3) {
                var path = icon_view.get_path_at_pos ((int) ev.x, (int) ev.y);
                if (path != null) {
                    if (!icon_view.path_is_selected (path)) {
                        icon_view.unselect_all ();
                        icon_view.select_path (path);
                    }
                } else {
                    icon_view.unselect_all ();
                }
                popup_context_menu (ev);
                return true;
            }
            return false;
        }

        private bool on_list_view_button_press (Gdk.EventButton ev) {
            if (ev.button == 3) {
                Gtk.TreePath path;
                if (list_view.get_path_at_pos ((int) ev.x, (int) ev.y, out path, null, null, null)) {
                    var sel = list_view.get_selection ();
                    if (!sel.path_is_selected (path)) {
                        sel.unselect_all ();
                        sel.select_path (path);
                    }
                } else {
                    list_view.get_selection ().unselect_all ();
                }
                popup_context_menu (ev);
                return true;
            }
            return false;
        }

        private void popup_context_menu (Gdk.EventButton ev) {
            var menu = new Gtk.Menu ();
            var sel = get_selected_files ();

            if (sel.length > 0) {
                add_menu_item (menu, "_Open", null, 0, 0, () => {
                    for (uint i = 0; i < sel.length; i++) {
                        open_file_smart (sel[i]);
                    }
                });
                if (sel.length == 1) {
                    bool single_is_dir = false;
                    try {
                        var info = sel[0].query_info ("standard::type", FileQueryInfoFlags.NONE, null);
                        single_is_dir = (info.get_file_type () == FileType.DIRECTORY);
                    } catch (Error e) {}
                    if (single_is_dir) {
                        add_menu_item (menu, "Open in New _Window", null, 0, 0, () => {
                            var win = new FileManagerWindow (application, sel[0]);
                            win.show_all ();
                        });
                        add_menu_item (menu, "Open in _Terminal", null, 0, 0, () => open_in_terminal (sel[0]));
                    } else if (sel[0].get_path () != null) {
                        add_menu_item (menu, "Open with _Text Editor", null, 0, 0, () => {
                            spawn_app ({ "/opt/unity-7.8/bin/unity-notes", sel[0].get_path () });
                        });
                        if (is_media_file (sel[0])) {
                            add_menu_item (menu, "Play in _Media Player", null, 0, 0, () => {
                                spawn_app ({ "/opt/unity-7.8/bin/unity-media-player", sel[0].get_path () });
                            });
                        }
                    }
                    if (sel[0].get_path () != null && is_archive_file (sel[0])) {
                        add_menu_item (menu, "_Extract Here", null, 0, 0, () => {
                            spawn_app ({ "/opt/unity-7.8/bin/unity-archiver", "--extract-here", sel[0].get_path () });
                        });
                        add_menu_item (menu, "Open in _Archive Manager…", null, 0, 0, () => {
                            spawn_app ({ "/opt/unity-7.8/bin/unity-archiver", sel[0].get_path () });
                        });
                    }
                }
                add_menu_item (menu, "_Compress…", null, 0, 0, () => {
                    string[] argv = { "/opt/unity-7.8/bin/unity-archiver", "--compress" };
                    for (uint i = 0; i < sel.length; i++) {
                        if (sel[i].get_path () != null) argv += sel[i].get_path ();
                    }
                    if (argv.length > 2) spawn_app (argv);
                });
                menu.append (new Gtk.SeparatorMenuItem ());
                add_menu_item (menu, "Cu_t", null, 0, 0, () => action_clipboard_copy (true));
                add_menu_item (menu, "_Copy", null, 0, 0, () => action_clipboard_copy (false));
                add_menu_item (menu, "Copy _Path", null, 0, 0, () => action_copy_paths ());
                add_menu_item (menu, "_Duplicate", null, 0, 0, () => action_duplicate ());
                if (sel.length == 1) {
                    add_menu_item (menu, "_Rename…", null, 0, 0, () => action_rename ());
                }
                add_menu_item (menu, "Move to _Trash", null, 0, 0, () => action_trash (false));
                add_menu_item (menu, "Delete _Permanently", null, 0, 0, () => action_trash (true));
                menu.append (new Gtk.SeparatorMenuItem ());
                add_menu_item (menu, "_Properties", null, 0, 0, () => action_properties ());
            } else {
                if (current_dir.get_uri ().has_prefix ("trash://")) {
                    add_menu_item (menu, "_Empty Trash", null, 0, 0, () => action_empty_trash ());
                    menu.append (new Gtk.SeparatorMenuItem ());
                }
                add_menu_item (menu, "New _Folder…", null, 0, 0, () => action_new_folder ());
                add_menu_item (menu, "New _Document…", null, 0, 0, () => action_new_document ());
                menu.append (new Gtk.SeparatorMenuItem ());
                add_menu_item (menu, "_Paste", null, 0, 0, () => action_paste ());
                menu.append (new Gtk.SeparatorMenuItem ());
                add_menu_item (menu, "Open in _Terminal", null, 0, 0, () => open_in_terminal (current_dir));
                add_menu_item (menu, "_Properties", null, 0, 0, () => action_properties ());
            }

            menu.show_all ();
            menu.popup_at_pointer (ev);
        }

        private bool on_key_press (Gdk.EventKey ev) {
            if (location_entry.has_focus || search_entry.has_focus) return false;
            bool ctrl = (ev.state & Gdk.ModifierType.CONTROL_MASK) != 0;
            bool shift = (ev.state & Gdk.ModifierType.SHIFT_MASK) != 0;

            if (ctrl && ev.keyval == Gdk.Key.f) {
                toggle_search (!btn_search.active);
                return true;
            }
            if (ctrl && ev.keyval == Gdk.Key.d) {
                action_duplicate ();
                return true;
            }
            if (ctrl && shift && (ev.keyval == Gdk.Key.C || ev.keyval == Gdk.Key.c)) {
                action_copy_paths ();
                return true;
            }
            if (ev.keyval == Gdk.Key.F2) {
                action_rename ();
                return true;
            }
            if (ev.keyval == Gdk.Key.Delete) {
                action_trash (shift);
                return true;
            }
            if (ev.keyval == Gdk.Key.BackSpace) {
                go_up ();
                return true;
            }
            if (ev.keyval == Gdk.Key.F5) {
                reload_directory ();
                return true;
            }
            return false;
        }

        private void action_select_all () {
            if (list_mode) list_view.get_selection ().select_all ();
            else icon_view.select_all ();
        }

        private void action_new_folder () {
            string? name = prompt_text ("New Folder", "Folder name:", "Untitled Folder");
            if (name == null || name.strip ().length == 0) return;
            try {
                current_dir.get_child (name.strip ()).make_directory (null);
                reload_directory ();
            } catch (Error e) {
                show_error ("Cannot Create Folder", e.message);
            }
        }

        private void action_new_document () {
            string? name = prompt_text ("New Document", "File name:", "Untitled Document.txt");
            if (name == null || name.strip ().length == 0) return;
            try {
                var f = current_dir.get_child (name.strip ());
                var stream = f.create (FileCreateFlags.NONE, null);
                stream.close (null);
                reload_directory ();
            } catch (Error e) {
                show_error ("Cannot Create Document", e.message);
            }
        }

        private void action_rename () {
            var sel = get_selected_files ();
            if (sel.length != 1) return;
            var target = sel[0];
            string cur = target.get_basename () ?? "";
            string? next = prompt_text ("Rename", "New name:", cur);
            if (next == null || next.strip ().length == 0 || next.strip () == cur) return;
            try {
                target.set_display_name (next.strip (), null);
                reload_directory ();
            } catch (Error e) {
                show_error ("Rename Failed", e.message);
            }
        }

        private void delete_recursive (File f) throws Error {
            var info = f.query_info ("standard::type", FileQueryInfoFlags.NOFOLLOW_SYMLINKS, null);
            if (info.get_file_type () == FileType.DIRECTORY) {
                var en = f.enumerate_children ("standard::name", FileQueryInfoFlags.NOFOLLOW_SYMLINKS, null);
                FileInfo? child_info;
                while ((child_info = en.next_file (null)) != null) {
                    delete_recursive (f.get_child (child_info.get_name ()));
                }
            }
            f.delete (null);
        }

        private void copy_recursive_dup (File src, File dst) throws Error {
            var info = src.query_info ("standard::type", FileQueryInfoFlags.NOFOLLOW_SYMLINKS, null);
            if (info.get_file_type () == FileType.DIRECTORY) {
                dst.make_directory_with_parents (null);
                var en = src.enumerate_children ("standard::name", FileQueryInfoFlags.NOFOLLOW_SYMLINKS, null);
                FileInfo? ci;
                while ((ci = en.next_file (null)) != null) {
                    copy_recursive_dup (src.get_child (ci.get_name ()), dst.get_child (ci.get_name ()));
                }
            } else {
                src.copy (dst, FileCopyFlags.NONE, null, null);
            }
        }

        private void action_copy_paths () {
            var sel = get_selected_files ();
            if (sel.length == 0) return;
            var sb = new StringBuilder ();
            for (uint i = 0; i < sel.length; i++) {
                if (i > 0) sb.append ("\n");
                sb.append (sel[i].get_path () ?? sel[i].get_uri ());
            }
            Gtk.Clipboard.get (Gdk.SELECTION_CLIPBOARD).set_text (sb.str, -1);
            status_label.label = @"Copied $(sel.length) path(s) to clipboard";
        }

        private void action_duplicate () {
            var sel = get_selected_files ();
            if (sel.length == 0) return;
            for (uint i = 0; i < sel.length; i++) {
                string base_name = sel[i].get_basename () ?? "copy";
                var parent = sel[i].get_parent () ?? current_dir;
                string cand_name = @"$base_name (copy)";
                int n = 2;
                while (parent.get_child (cand_name).query_exists ()) {
                    cand_name = @"$base_name (copy $n)";
                    n++;
                }
                try {
                    copy_recursive_dup (sel[i], parent.get_child (cand_name));
                } catch (Error e) {
                    show_error ("Duplicate Failed", e.message);
                }
            }
            reload_directory ();
        }

        private void action_trash (bool permanent) {
            var sel = get_selected_files ();
            if (sel.length == 0) return;
            if (permanent) {
                var dlg = new Gtk.MessageDialog (this, Gtk.DialogFlags.MODAL, Gtk.MessageType.WARNING, Gtk.ButtonsType.YES_NO,
                    "Permanently delete %u item(s)? This cannot be undone.", sel.length);
                int r = dlg.run ();
                dlg.destroy ();
                if (r != Gtk.ResponseType.YES) return;
            }
            for (uint i = 0; i < sel.length; i++) {
                try {
                    if (permanent) delete_recursive (sel[i]);
                    else sel[i].trash (null);
                } catch (Error e) {
                    show_error ("Delete Failed", e.message);
                }
            }
            reload_directory ();
        }

        private void action_empty_trash () {
            var dlg = new Gtk.MessageDialog (this, Gtk.DialogFlags.MODAL, Gtk.MessageType.WARNING, Gtk.ButtonsType.YES_NO,
                "Empty all items from Trash?");
            int r = dlg.run ();
            dlg.destroy ();
            if (r != Gtk.ResponseType.YES) return;
            try {
                var trash = File.new_for_uri ("trash:///");
                var en = trash.enumerate_children ("standard::name", FileQueryInfoFlags.NONE, null);
                FileInfo? info;
                while ((info = en.next_file (null)) != null) {
                    trash.get_child (info.get_name ()).delete (null);
                }
                if (current_dir.get_uri ().has_prefix ("trash://")) reload_directory ();
            } catch (Error e) {
                show_error ("Empty Trash Failed", e.message);
            }
        }

        private string[] clip_uris = {};
        private bool clip_is_cut = false;

        private void action_clipboard_copy (bool cut) {
            var sel = get_selected_files ();
            if (sel.length == 0) return;
            clip_uris = {};
            for (uint i = 0; i < sel.length; i++) clip_uris += sel[i].get_uri ();
            clip_is_cut = cut;

            var cb = Gtk.Clipboard.get (Gdk.SELECTION_CLIPBOARD);
            Gtk.TargetEntry[] targets = {
                { "x-special/gnome-copied-files", 0, 1 },
                { "text/uri-list", 0, 2 },
                { "UTF8_STRING", 0, 3 }
            };
            cb.set_with_owner (targets, (clipboard, sel_data, info, owner) => {
                var w = owner as FileManagerWindow;
                if (w == null) return;
                if (info == 1) {
                    var payload = (w.clip_is_cut ? "cut\n" : "copy\n") + string.joinv ("\n", w.clip_uris);
                    sel_data.set (Gdk.Atom.intern ("x-special/gnome-copied-files", false), 8, payload.data);
                } else if (info == 2) {
                    sel_data.set_uris (w.clip_uris);
                } else {
                    sel_data.set_text (string.joinv ("\n", w.clip_uris), -1);
                }
            }, (clipboard, owner) => {}, this);
        }

        private void copy_recursive (File src, File dst) throws Error {
            var info = src.query_info ("standard::type", FileQueryInfoFlags.NONE, null);
            if (info.get_file_type () == FileType.DIRECTORY) {
                if (!dst.query_exists ()) dst.make_directory (null);
                var en = src.enumerate_children ("standard::name", FileQueryInfoFlags.NONE, null);
                FileInfo? child;
                while ((child = en.next_file (null)) != null) {
                    copy_recursive (src.get_child (child.get_name ()), dst.get_child (child.get_name ()));
                }
            } else {
                src.copy (dst, FileCopyFlags.OVERWRITE, null, null);
            }
        }

        private void action_paste () {
            var cb = Gtk.Clipboard.get (Gdk.SELECTION_CLIPBOARD);
            var atom = Gdk.Atom.intern ("x-special/gnome-copied-files", false);
            var data = cb.wait_for_contents (atom);
            bool is_cut = false;
            string[] uris = {};

            if (data != null && data.get_length () > 0) {
                string raw = (string) data.get_data ();
                var lines = raw.strip ().split ("\n");
                if (lines.length >= 2) {
                    is_cut = (lines[0].strip () == "cut");
                    for (int i = 1; i < lines.length; i++) {
                        if (lines[i].strip ().length > 0) uris += lines[i].strip ();
                    }
                }
            } else {
                var u = cb.wait_for_uris ();
                if (u != null) uris = u;
            }

            foreach (var u in uris) {
                var src = File.new_for_uri (u);
                string base_name = src.get_basename () ?? "pasted";
                var dst = current_dir.get_child (base_name);
                if (dst.equal (src) && !is_cut) {
                    dst = current_dir.get_child (@"Copy of $base_name");
                }
                try {
                    if (is_cut) src.move (dst, FileCopyFlags.OVERWRITE, null, null);
                    else copy_recursive (src, dst);
                } catch (Error e) {
                    show_error ("Paste Failed", e.message);
                }
            }
            reload_directory ();
        }

        private void open_in_terminal (File dir) {
            string? path = dir.get_path ();
            if (path == null) path = Environment.get_home_dir ();
            string[] terms = { "/opt/unity-7.8/bin/unity-terminal", "unity-terminal", "gnome-terminal", "x-terminal-emulator", "xterm" };
            foreach (var t in terms) {
                if (t.has_prefix ("/") ? FileUtils.test (t, FileTest.IS_EXECUTABLE) : (Environment.find_program_in_path (t) != null)) {
                    try {
                        Process.spawn_async (path, { t, "--working-directory", path }, Environ.get (), SpawnFlags.SEARCH_PATH, null, null);
                        return;
                    } catch (Error e) {}
                }
            }
        }

        private void action_properties () {
            var sel = get_selected_files ();
            var f = sel.length > 0 ? sel[0] : current_dir;
            try {
                var info = f.query_info ("standard::*,time::modified,unix::mode", FileQueryInfoFlags.NONE, null);
                var dt = info.get_modification_date_time ();
                string mod = dt != null ? dt.to_local ().format ("%Y-%m-%d %H:%M:%S") : "Unknown";
                string ctype = info.get_content_type () ?? "unknown";
                string msg =
                    @"Name: $(info.get_display_name ())\n" +
                    @"Type: $(ContentType.get_description (ctype)) ($ctype)\n" +
                    @"Location: $(f.get_path () ?? f.get_uri ())\n" +
                    @"Size: $(format_size ((uint64) info.get_size ())) ($(info.get_size ()) bytes)\n" +
                    @"Modified: $mod";
                var dlg = new Gtk.MessageDialog (this, Gtk.DialogFlags.MODAL, Gtk.MessageType.INFO, Gtk.ButtonsType.CLOSE, "%s", msg);
                dlg.title = @"$(info.get_display_name ()) — Properties";
                dlg.run ();
                dlg.destroy ();
            } catch (Error e) {
                show_error ("Properties Error", e.message);
            }
        }

        private string? prompt_text (string title_str, string prompt, string def_val) {
            var dlg = new Gtk.Dialog.with_buttons (title_str, this, Gtk.DialogFlags.MODAL,
                "_Cancel", Gtk.ResponseType.CANCEL, "_OK", Gtk.ResponseType.OK);
            dlg.set_default_response (Gtk.ResponseType.OK);
            var box = dlg.get_content_area ();
            box.margin = 12;
            box.spacing = 8;
            box.pack_start (new Gtk.Label (prompt), false, false, 0);
            var entry = new Gtk.Entry ();
            entry.set_text (def_val);
            entry.activates_default = true;
            box.pack_start (entry, false, false, 0);
            dlg.show_all ();
            string? res = null;
            if (dlg.run () == Gtk.ResponseType.OK) res = entry.get_text ();
            dlg.destroy ();
            return res;
        }

        private void show_error (string heading, string detail) {
            var dlg = new Gtk.MessageDialog (this, Gtk.DialogFlags.MODAL, Gtk.MessageType.ERROR, Gtk.ButtonsType.CLOSE, "%s", heading);
            dlg.secondary_text = detail;
            dlg.run ();
            dlg.destroy ();
        }

        private void show_about () {
            var dlg = new Gtk.AboutDialog ();
            dlg.transient_for = this;
            dlg.program_name = "Files";
            dlg.version = "7.8.1";
            dlg.comments = "Native GTK3/GIO File Manager & Desktop Backend with Cloud Drives";
            dlg.logo_icon_name = "system-file-manager";
            dlg.run ();
            dlg.destroy ();
        }
    }

    public class FilesApplication : Gtk.Application {
        public FilesApplication () {
            Object (application_id: "org.unity78.Files", flags: ApplicationFlags.HANDLES_OPEN | ApplicationFlags.HANDLES_COMMAND_LINE);
        }

        protected override void activate () {
            var win = new FileManagerWindow (this);
            win.show_all ();
        }

        protected override int command_line (ApplicationCommandLine cmdline) {
            var args = cmdline.get_arguments ();
            bool opened = false;
            for (int i = 1; i < args.length; i++) {
                string a = args[i];
                File? target = null;
                if (a == "--downloads") {
                    target = File.new_for_path (Environment.get_user_special_dir (UserDirectory.DOWNLOAD) ?? Environment.get_home_dir ());
                } else if (a == "--documents") {
                    target = File.new_for_path (Environment.get_user_special_dir (UserDirectory.DOCUMENTS) ?? Environment.get_home_dir ());
                } else if (a == "--desktop") {
                    target = File.new_for_path (Environment.get_user_special_dir (UserDirectory.DESKTOP) ?? Environment.get_home_dir ());
                } else if (a == "--trash") {
                    target = File.new_for_uri ("trash:///");
                } else if (!a.has_prefix ("-")) {
                    target = a.contains ("://") ? File.new_for_uri (a) : File.new_for_path (a);
                }
                if (target != null) {
                    var win = new FileManagerWindow (this, target);
                    win.show_all ();
                    opened = true;
                }
            }
            if (!opened) activate ();
            return 0;
        }

        protected override void open (File[] files, string hint) {
            foreach (var f in files) {
                var win = new FileManagerWindow (this, f);
                win.show_all ();
            }
        }
    }

    public static int main (string[] args) {
        var app = new FilesApplication ();
        return app.run (args);
    }
}
