/*
 * Unity 7.8 Clock — Native GTK3 World Clock, Alarms, Stopwatch & Timer
 * Classic Unity 7 Global Menu / HUD support, Wayland/Mir ready.
 */

using Gtk;
using Gdk;
using GLib;
using Cairo;

namespace UnityClock {

    private class WorldEntry {
        public string label;
        public string tz_id;
        public WorldEntry (string label, string tz_id) {
            this.label = label;
            this.tz_id = tz_id;
        }
    }

    private class AlarmEntry {
        public string label;
        public int hour;
        public int minute;
        public bool enabled;
        public int last_fired_minute = -1;
        public AlarmEntry (string label, int hour, int minute, bool enabled = true) {
            this.label = label;
            this.hour = hour;
            this.minute = minute;
            this.enabled = enabled;
        }
    }

    public class ClockWindow : Gtk.ApplicationWindow {
        private Gtk.Stack stack;
        private Gtk.FlowBox world_flow;
        private Gtk.ListBox alarm_list;

        private GenericArray<WorldEntry> worlds = new GenericArray<WorldEntry> ();
        private GenericArray<AlarmEntry> alarms = new GenericArray<AlarmEntry> ();

        /* Stopwatch state */
        private Gtk.Label sw_label;
        private Gtk.Button sw_start_btn;
        private Gtk.Button sw_lap_btn;
        private Gtk.ListBox sw_laps;
        private bool sw_running = false;
        private int64 sw_start_us = 0;
        private int64 sw_accum_us = 0;
        private int64 sw_last_lap_us = 0;
        private int sw_lap_count = 0;

        /* Timer state */
        private Gtk.SpinButton tm_h;
        private Gtk.SpinButton tm_m;
        private Gtk.SpinButton tm_s;
        private Gtk.DrawingArea tm_ring;
        private Gtk.Button tm_start_btn;
        private bool tm_running = false;
        private int64 tm_total_ms = 5 * 60 * 1000;
        private int64 tm_remain_ms = 5 * 60 * 1000;
        private int64 tm_last_tick_us = 0;

        private string config_path;

        public ClockWindow (Gtk.Application app, string? initial_tab = null) {
            Object (application: app, title: "Unity Clock");
            set_default_size (640, 480);
            set_icon_name ("preferences-system-time");

            string cfg_dir = GLib.Path.build_filename (Environment.get_user_config_dir (), "unity-7.8");
            DirUtils.create_with_parents (cfg_dir, 0755);
            config_path = GLib.Path.build_filename (cfg_dir, "clocks.json");

            Notify.init ("Unity Clock");
            load_config ();
            build_ui ();

            if (initial_tab != null) {
                stack.set_visible_child_name (initial_tab);
            }

            /* 1s ticker for world clocks & alarms */
            Timeout.add_seconds (1, () => {
                refresh_world_clocks ();
                check_alarms ();
                return true;
            });

            /* 50ms ticker for smooth stopwatch & timer */
            Timeout.add (50, () => {
                tick_stopwatch ();
                tick_timer ();
                return true;
            });
        }

        private void build_ui () {
            var css = new Gtk.CssProvider ();
            try {
                css.load_from_data ("""
                    .clock-card {
                        border: 1px solid rgba(128, 128, 128, 0.35);
                        border-radius: 8px;
                        padding: 12px 16px;
                        background-color: rgba(128, 128, 128, 0.08);
                    }
                    .clock-big {
                        font-size: 28px;
                        font-weight: 300;
                        font-family: monospace;
                    }
                    .clock-huge {
                        font-size: 46px;
                        font-weight: 300;
                        font-family: monospace;
                    }
                    .clock-sub {
                        font-size: 12px;
                        opacity: 0.72;
                    }
                """);
                Gtk.StyleContext.add_provider_for_screen (
                    Gdk.Screen.get_default (), css, Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION);
            } catch (Error e) {}

            var root = new Gtk.Box (Gtk.Orientation.VERTICAL, 0);
            add (root);

            /* Classic Unity Global Menu */
            var mb = new Gtk.MenuBar ();
            var m_clock = new Gtk.Menu ();
            var mi_clock = new Gtk.MenuItem.with_mnemonic ("_Clock");
            mi_clock.set_submenu (m_clock);
            var mi_add_w = new Gtk.MenuItem.with_mnemonic ("Add _World Clock…");
            mi_add_w.activate.connect (() => prompt_add_world ());
            m_clock.append (mi_add_w);
            var mi_add_a = new Gtk.MenuItem.with_mnemonic ("Add _Alarm…");
            mi_add_a.activate.connect (() => prompt_add_alarm ());
            m_clock.append (mi_add_a);
            m_clock.append (new Gtk.SeparatorMenuItem ());
            var mi_quit = new Gtk.MenuItem.with_mnemonic ("_Quit");
            mi_quit.activate.connect (() => close ());
            m_clock.append (mi_quit);
            mb.append (mi_clock);

            var m_view = new Gtk.Menu ();
            var mi_view = new Gtk.MenuItem.with_mnemonic ("_View");
            mi_view.set_submenu (m_view);
            string[,] tabs = { { "_World", "world" }, { "_Alarm", "alarm" }, { "_Stopwatch", "stopwatch" }, { "_Timer", "timer" } };
            for (int i = 0; i < 4; i++) {
                string tname = tabs[i, 1];
                var mi = new Gtk.MenuItem.with_mnemonic (tabs[i, 0]);
                mi.activate.connect (() => stack.set_visible_child_name (tname));
                m_view.append (mi);
            }
            mb.append (mi_view);

            var m_help = new Gtk.Menu ();
            var mi_help = new Gtk.MenuItem.with_mnemonic ("_Help");
            mi_help.set_submenu (m_help);
            var mi_about = new Gtk.MenuItem.with_mnemonic ("_About Unity Clock");
            mi_about.activate.connect (() => {
                var dlg = new Gtk.AboutDialog ();
                dlg.transient_for = this;
                dlg.program_name = "Unity Clock";
                dlg.version = "7.8.0";
                dlg.comments = "Native GTK3 World Clocks, Alarms, Stopwatch & Timer for Unity 7.8";
                dlg.logo_icon_name = "preferences-system-time";
                dlg.run ();
                dlg.destroy ();
            });
            m_help.append (mi_about);
            mb.append (mi_help);
            root.pack_start (mb, false, false, 0);

            /* Mode Switcher Bar */
            stack = new Gtk.Stack ();
            stack.transition_type = Gtk.StackTransitionType.SLIDE_LEFT_RIGHT;
            stack.transition_duration = 160;

            var top_bar = new Gtk.Box (Gtk.Orientation.HORIZONTAL, 8);
            top_bar.margin = 8;
            var switcher = new Gtk.StackSwitcher ();
            switcher.stack = stack;
            switcher.halign = Gtk.Align.CENTER;
            top_bar.set_center_widget (switcher);
            root.pack_start (top_bar, false, false, 0);
            root.pack_start (new Gtk.Separator (Gtk.Orientation.HORIZONTAL), false, false, 0);

            stack.add_titled (build_world_tab (), "world", "World");
            stack.add_titled (build_alarm_tab (), "alarm", "Alarm");
            stack.add_titled (build_stopwatch_tab (), "stopwatch", "Stopwatch");
            stack.add_titled (build_timer_tab (), "timer", "Timer");
            root.pack_start (stack, true, true, 0);

            refresh_world_clocks ();
            rebuild_alarms ();
        }

        private Gtk.Widget build_world_tab () {
            var box = new Gtk.Box (Gtk.Orientation.VERTICAL, 8);
            box.margin = 12;

            var hdr = new Gtk.Box (Gtk.Orientation.HORIZONTAL, 8);
            var lbl = new Gtk.Label ("World Clocks");
            lbl.halign = Gtk.Align.START;
            hdr.pack_start (lbl, true, true, 0);
            var add_btn = new Gtk.Button.with_label ("+ Add City");
            add_btn.clicked.connect (() => prompt_add_world ());
            hdr.pack_end (add_btn, false, false, 0);
            box.pack_start (hdr, false, false, 0);

            world_flow = new Gtk.FlowBox ();
            world_flow.valign = Gtk.Align.START;
            world_flow.selection_mode = Gtk.SelectionMode.NONE;
            world_flow.column_spacing = 12;
            world_flow.row_spacing = 12;
            world_flow.max_children_per_line = 3;

            var sw = new Gtk.ScrolledWindow (null, null);
            sw.set_policy (Gtk.PolicyType.NEVER, Gtk.PolicyType.AUTOMATIC);
            sw.add (world_flow);
            box.pack_start (sw, true, true, 0);
            return box;
        }

        private void refresh_world_clocks () {
            foreach (var c in world_flow.get_children ()) world_flow.remove (c);

            var now_utc = new DateTime.now_utc ();
            for (uint i = 0; i < worlds.length; i++) {
                uint idx = i;
                var w = worlds[i];
                TimeZone tz;
                if (w.tz_id == "Local") {
                    tz = new TimeZone.local ();
                } else {
                    try {
                        tz = new TimeZone.identifier (w.tz_id);
                    } catch (Error e) {
                        tz = new TimeZone.local ();
                    }
                }
                var local_dt = now_utc.to_timezone (tz);
                int hr = local_dt.get_hour ();
                string phase = (hr >= 6 && hr < 18) ? "☀ Day" : "☾ Night";
                int off_m = (int) (local_dt.get_utc_offset () / 60000000);
                string off_str = "UTC%s%02d:%02d".printf (off_m >= 0 ? "+" : "-", off_m.abs () / 60, off_m.abs () % 60);

                var card = new Gtk.Box (Gtk.Orientation.VERTICAL, 4);
                card.get_style_context ().add_class ("clock-card");
                card.set_size_request (180, -1);

                var top = new Gtk.Box (Gtk.Orientation.HORIZONTAL, 4);
                var name_lbl = new Gtk.Label (w.label);
                name_lbl.halign = Gtk.Align.START;
                top.pack_start (name_lbl, true, true, 0);
                var rm_btn = new Gtk.Button.from_icon_name ("window-close-symbolic", Gtk.IconSize.MENU);
                rm_btn.relief = Gtk.ReliefStyle.NONE;
                rm_btn.tooltip_text = "Remove";
                rm_btn.clicked.connect (() => {
                    worlds.remove_index (idx);
                    save_config ();
                    refresh_world_clocks ();
                });
                top.pack_end (rm_btn, false, false, 0);
                card.pack_start (top, false, false, 0);

                var t_lbl = new Gtk.Label (local_dt.format ("%H:%M:%S"));
                t_lbl.halign = Gtk.Align.START;
                t_lbl.get_style_context ().add_class ("clock-big");
                card.pack_start (t_lbl, false, false, 0);

                var sub = new Gtk.Label (@"$(local_dt.format ("%a, %b %d"))  •  $phase  •  $off_str");
                sub.halign = Gtk.Align.START;
                sub.get_style_context ().add_class ("clock-sub");
                card.pack_start (sub, false, false, 0);

                world_flow.add (card);
            }
            world_flow.show_all ();
        }

        private void prompt_add_world () {
            string[,] presets = {
                { "Local Time", "Local" },
                { "London", "Europe/London" },
                { "New York", "America/New_York" },
                { "San Francisco", "America/Los_Angeles" },
                { "Tokyo", "Asia/Tokyo" },
                { "New Delhi / Kolkata", "Asia/Kolkata" },
                { "Dubai", "Asia/Dubai" },
                { "Singapore", "Asia/Singapore" },
                { "Sydney", "Australia/Sydney" },
                { "Paris", "Europe/Paris" },
                { "Berlin", "Europe/Berlin" },
                { "Toronto", "America/Toronto" },
                { "UTC", "UTC" }
            };

            var dlg = new Gtk.Dialog.with_buttons ("Add World Clock", this, Gtk.DialogFlags.MODAL,
                "_Cancel", Gtk.ResponseType.CANCEL, "_Add", Gtk.ResponseType.OK);
            var area = dlg.get_content_area ();
            area.margin = 12;
            area.spacing = 8;

            var combo = new Gtk.ComboBoxText ();
            for (int i = 0; i < presets.length[0]; i++) {
                combo.append (presets[i, 1], @"$(presets[i, 0]) ($(presets[i, 1]))");
            }
            combo.active = 1;
            area.pack_start (new Gtk.Label ("Select a city or enter custom IANA timezone:"), false, false, 0);
            area.pack_start (combo, false, false, 0);

            var custom_tz = new Gtk.Entry ();
            custom_tz.placeholder_text = "Optional custom IANA TZ (e.g. Europe/Zurich)";
            area.pack_start (custom_tz, false, false, 0);

            var custom_name = new Gtk.Entry ();
            custom_name.placeholder_text = "Optional display label";
            area.pack_start (custom_name, false, false, 0);

            dlg.show_all ();
            if (dlg.run () == Gtk.ResponseType.OK) {
                string tz_id = custom_tz.get_text ().strip ();
                string lbl = custom_name.get_text ().strip ();
                if (tz_id.length == 0) {
                    int a = combo.active;
                    if (a >= 0) {
                        tz_id = presets[a, 1];
                        if (lbl.length == 0) lbl = presets[a, 0];
                    }
                } else if (lbl.length == 0) {
                    lbl = tz_id;
                }
                if (tz_id.length > 0) {
                    worlds.add (new WorldEntry (lbl, tz_id));
                    save_config ();
                    refresh_world_clocks ();
                }
            }
            dlg.destroy ();
        }

        private Gtk.Widget build_alarm_tab () {
            var box = new Gtk.Box (Gtk.Orientation.VERTICAL, 8);
            box.margin = 12;

            var hdr = new Gtk.Box (Gtk.Orientation.HORIZONTAL, 8);
            var lbl = new Gtk.Label ("Alarms");
            lbl.halign = Gtk.Align.START;
            hdr.pack_start (lbl, true, true, 0);
            var add_btn = new Gtk.Button.with_label ("+ New Alarm");
            add_btn.clicked.connect (() => prompt_add_alarm ());
            hdr.pack_end (add_btn, false, false, 0);
            box.pack_start (hdr, false, false, 0);

            alarm_list = new Gtk.ListBox ();
            alarm_list.selection_mode = Gtk.SelectionMode.NONE;
            var sw = new Gtk.ScrolledWindow (null, null);
            sw.set_policy (Gtk.PolicyType.NEVER, Gtk.PolicyType.AUTOMATIC);
            sw.add (alarm_list);
            box.pack_start (sw, true, true, 0);
            return box;
        }

        private void rebuild_alarms () {
            foreach (var c in alarm_list.get_children ()) alarm_list.remove (c);
            for (uint i = 0; i < alarms.length; i++) {
                uint idx = i;
                var a = alarms[i];
                var row = new Gtk.Box (Gtk.Orientation.HORIZONTAL, 12);
                row.margin = 10;

                var t = new Gtk.Label ("%02d:%02d".printf (a.hour, a.minute));
                t.get_style_context ().add_class ("clock-big");
                row.pack_start (t, false, false, 0);

                var l = new Gtk.Label (a.label);
                l.halign = Gtk.Align.START;
                row.pack_start (l, true, true, 0);

                var sw = new Gtk.Switch ();
                sw.active = a.enabled;
                sw.valign = Gtk.Align.CENTER;
                sw.notify["active"].connect (() => {
                    a.enabled = sw.active;
                    save_config ();
                });
                row.pack_end (sw, false, false, 0);

                var del = new Gtk.Button.from_icon_name ("user-trash-symbolic", Gtk.IconSize.BUTTON);
                del.relief = Gtk.ReliefStyle.NONE;
                del.clicked.connect (() => {
                    alarms.remove_index (idx);
                    save_config ();
                    rebuild_alarms ();
                });
                row.pack_end (del, false, false, 0);

                alarm_list.add (row);
            }
            alarm_list.show_all ();
        }

        private void prompt_add_alarm () {
            var dlg = new Gtk.Dialog.with_buttons ("New Alarm", this, Gtk.DialogFlags.MODAL,
                "_Cancel", Gtk.ResponseType.CANCEL, "_Save", Gtk.ResponseType.OK);
            var area = dlg.get_content_area ();
            area.margin = 12;
            area.spacing = 8;

            var tbox = new Gtk.Box (Gtk.Orientation.HORIZONTAL, 8);
            var now = new DateTime.now_local ();
            var sp_h = new Gtk.SpinButton.with_range (0, 23, 1);
            sp_h.value = now.get_hour ();
            var sp_m = new Gtk.SpinButton.with_range (0, 59, 1);
            sp_m.value = (now.get_minute () + 5) % 60;
            tbox.pack_start (new Gtk.Label ("Hour:"), false, false, 0);
            tbox.pack_start (sp_h, false, false, 0);
            tbox.pack_start (new Gtk.Label ("Minute:"), false, false, 0);
            tbox.pack_start (sp_m, false, false, 0);
            area.pack_start (tbox, false, false, 0);

            var ent = new Gtk.Entry ();
            ent.set_text ("Alarm");
            area.pack_start (new Gtk.Label ("Label:"), false, false, 0);
            area.pack_start (ent, false, false, 0);

            dlg.show_all ();
            if (dlg.run () == Gtk.ResponseType.OK) {
                alarms.add (new AlarmEntry (ent.get_text ().strip () == "" ? "Alarm" : ent.get_text ().strip (),
                    sp_h.get_value_as_int (), sp_m.get_value_as_int (), true));
                save_config ();
                rebuild_alarms ();
            }
            dlg.destroy ();
        }

        private void check_alarms () {
            var now = new DateTime.now_local ();
            int key = now.get_hour () * 60 + now.get_minute ();
            for (uint i = 0; i < alarms.length; i++) {
                var a = alarms[i];
                if (a.enabled && a.hour == now.get_hour () && a.minute == now.get_minute () && a.last_fired_minute != key) {
                    a.last_fired_minute = key;
                    fire_alert ("Unity Clock Alarm", @"$(a.label) — %02d:%02d".printf (a.hour, a.minute));
                }
            }
        }

        private Gtk.Widget build_stopwatch_tab () {
            var box = new Gtk.Box (Gtk.Orientation.VERTICAL, 12);
            box.margin = 16;

            sw_label = new Gtk.Label ("00:00.00");
            sw_label.get_style_context ().add_class ("clock-huge");
            box.pack_start (sw_label, false, false, 8);

            var btns = new Gtk.Box (Gtk.Orientation.HORIZONTAL, 10);
            btns.halign = Gtk.Align.CENTER;

            sw_start_btn = new Gtk.Button.with_label ("Start");
            sw_start_btn.set_size_request (100, 36);
            sw_start_btn.clicked.connect (() => {
                if (sw_running) {
                    sw_accum_us += get_monotonic_time () - sw_start_us;
                    sw_running = false;
                    sw_start_btn.label = "Resume";
                    sw_lap_btn.sensitive = false;
                } else {
                    sw_start_us = get_monotonic_time ();
                    sw_running = true;
                    sw_start_btn.label = "Pause";
                    sw_lap_btn.sensitive = true;
                }
            });
            btns.pack_start (sw_start_btn, false, false, 0);

            sw_lap_btn = new Gtk.Button.with_label ("Lap");
            sw_lap_btn.set_size_request (90, 36);
            sw_lap_btn.sensitive = false;
            sw_lap_btn.clicked.connect (() => {
                int64 cur = sw_accum_us + (sw_running ? (get_monotonic_time () - sw_start_us) : 0);
                int64 split = cur - sw_last_lap_us;
                sw_last_lap_us = cur;
                sw_lap_count++;
                var row = new Gtk.Label ("Lap %d    •    Split: %s    •    Total: %s".printf (
                    sw_lap_count, fmt_us (split), fmt_us (cur)));
                row.margin = 6;
                sw_laps.prepend (row);
                sw_laps.show_all ();
            });
            btns.pack_start (sw_lap_btn, false, false, 0);

            var reset_btn = new Gtk.Button.with_label ("Reset");
            reset_btn.set_size_request (90, 36);
            reset_btn.clicked.connect (() => {
                sw_running = false;
                sw_accum_us = 0;
                sw_last_lap_us = 0;
                sw_lap_count = 0;
                sw_start_btn.label = "Start";
                sw_lap_btn.sensitive = false;
                sw_label.label = "00:00.00";
                foreach (var c in sw_laps.get_children ()) sw_laps.remove (c);
            });
            btns.pack_start (reset_btn, false, false, 0);
            box.pack_start (btns, false, false, 0);

            sw_laps = new Gtk.ListBox ();
            sw_laps.selection_mode = Gtk.SelectionMode.NONE;
            var sc = new Gtk.ScrolledWindow (null, null);
            sc.set_policy (Gtk.PolicyType.NEVER, Gtk.PolicyType.AUTOMATIC);
            sc.add (sw_laps);
            box.pack_start (sc, true, true, 0);
            return box;
        }

        private string fmt_us (int64 us) {
            int64 cs = (us / 10000) % 100;
            int64 sec = (us / 1000000) % 60;
            int64 min = (us / 60000000);
            return "%02lld:%02lld.%02lld".printf (min, sec, cs);
        }

        private void tick_stopwatch () {
            if (!sw_running) return;
            int64 cur = sw_accum_us + (get_monotonic_time () - sw_start_us);
            sw_label.label = fmt_us (cur);
        }

        private Gtk.Widget build_timer_tab () {
            var box = new Gtk.Box (Gtk.Orientation.VERTICAL, 10);
            box.margin = 14;

            tm_ring = new Gtk.DrawingArea ();
            tm_ring.set_size_request (220, 200);
            tm_ring.draw.connect (draw_timer_ring);
            box.pack_start (tm_ring, true, true, 0);

            /* Presets */
            var pre = new Gtk.Box (Gtk.Orientation.HORIZONTAL, 6);
            pre.halign = Gtk.Align.CENTER;
            int[] mins = { 1, 5, 10, 15, 30 };
            foreach (int m in mins) {
                var b = new Gtk.Button.with_label (@"$(m)m");
                b.clicked.connect (() => {
                    tm_running = false;
                    tm_start_btn.label = "Start";
                    tm_h.value = 0; tm_m.value = m; tm_s.value = 0;
                    tm_total_ms = (int64) m * 60 * 1000;
                    tm_remain_ms = tm_total_ms;
                    tm_ring.queue_draw ();
                });
                pre.pack_start (b, false, false, 0);
            }
            box.pack_start (pre, false, false, 0);

            var spins = new Gtk.Box (Gtk.Orientation.HORIZONTAL, 6);
            spins.halign = Gtk.Align.CENTER;
            tm_h = new Gtk.SpinButton.with_range (0, 23, 1);
            tm_m = new Gtk.SpinButton.with_range (0, 59, 1);
            tm_m.value = 5;
            tm_s = new Gtk.SpinButton.with_range (0, 59, 1);
            spins.pack_start (tm_h, false, false, 0);
            spins.pack_start (new Gtk.Label ("h"), false, false, 0);
            spins.pack_start (tm_m, false, false, 0);
            spins.pack_start (new Gtk.Label ("m"), false, false, 0);
            spins.pack_start (tm_s, false, false, 0);
            spins.pack_start (new Gtk.Label ("s"), false, false, 0);
            box.pack_start (spins, false, false, 0);

            var btns = new Gtk.Box (Gtk.Orientation.HORIZONTAL, 10);
            btns.halign = Gtk.Align.CENTER;
            tm_start_btn = new Gtk.Button.with_label ("Start");
            tm_start_btn.set_size_request (100, 36);
            tm_start_btn.clicked.connect (() => {
                if (tm_running) {
                    tm_running = false;
                    tm_start_btn.label = "Resume";
                } else {
                    if (tm_remain_ms <= 0 || tm_start_btn.label == "Start") {
                        int64 ms = ((int64) tm_h.get_value_as_int () * 3600 +
                                    (int64) tm_m.get_value_as_int () * 60 +
                                    (int64) tm_s.get_value_as_int ()) * 1000;
                        if (ms <= 0) return;
                        tm_total_ms = ms;
                        tm_remain_ms = ms;
                    }
                    tm_last_tick_us = get_monotonic_time ();
                    tm_running = true;
                    tm_start_btn.label = "Pause";
                }
                tm_ring.queue_draw ();
            });
            btns.pack_start (tm_start_btn, false, false, 0);

            var rst = new Gtk.Button.with_label ("Reset");
            rst.set_size_request (90, 36);
            rst.clicked.connect (() => {
                tm_running = false;
                tm_start_btn.label = "Start";
                tm_total_ms = ((int64) tm_h.get_value_as_int () * 3600 +
                               (int64) tm_m.get_value_as_int () * 60 +
                               (int64) tm_s.get_value_as_int ()) * 1000;
                tm_remain_ms = tm_total_ms;
                tm_ring.queue_draw ();
            });
            btns.pack_start (rst, false, false, 0);
            box.pack_start (btns, false, false, 0);
            return box;
        }

        private void tick_timer () {
            if (!tm_running) return;
            int64 now = get_monotonic_time ();
            int64 delta_ms = (now - tm_last_tick_us) / 1000;
            tm_last_tick_us = now;
            tm_remain_ms -= delta_ms;
            if (tm_remain_ms <= 0) {
                tm_remain_ms = 0;
                tm_running = false;
                tm_start_btn.label = "Start";
                fire_alert ("Unity Clock Timer", "Time is up!");
            }
            tm_ring.queue_draw ();
        }

        private bool draw_timer_ring (Cairo.Context cr) {
            int w = tm_ring.get_allocated_width ();
            int h = tm_ring.get_allocated_height ();
            double cx = w / 2.0;
            double cy = h / 2.0;
            double rad = double.min (w, h) * 0.40;
            double frac = tm_total_ms > 0 ? (double) tm_remain_ms / (double) tm_total_ms : 0.0;

            cr.set_line_width (8.0);
            cr.set_source_rgba (0.5, 0.5, 0.5, 0.25);
            cr.arc (cx, cy, rad, 0, 2 * Math.PI);
            cr.stroke ();

            cr.set_source_rgb (0.914, 0.329, 0.125); /* Classic Ubuntu/Unity Orange #E95420 */
            cr.arc (cx, cy, rad, -Math.PI / 2.0, -Math.PI / 2.0 + 2 * Math.PI * frac);
            cr.stroke ();

            int64 tot_s = (tm_remain_ms + 999) / 1000;
            string txt = "%02lld:%02lld:%02lld".printf (tot_s / 3600, (tot_s % 3600) / 60, tot_s % 60);
            cr.select_font_face ("monospace", Cairo.FontSlant.NORMAL, Cairo.FontWeight.NORMAL);
            cr.set_font_size (26.0);
            Cairo.TextExtents ext;
            cr.text_extents (txt, out ext);
            var fg = get_style_context ().get_color (Gtk.StateFlags.NORMAL);
            cr.set_source_rgba (fg.red, fg.green, fg.blue, fg.alpha);
            cr.move_to (cx - ext.width / 2.0 - ext.x_bearing, cy + ext.height / 2.0);
            cr.show_text (txt);
            return false;
        }

        private void fire_alert (string summary, string body) {
            try {
                var n = new Notify.Notification (summary, body, "preferences-system-time");
                n.set_urgency (Notify.Urgency.CRITICAL);
                n.show ();
            } catch (Error e) {}
            CanberraGtk.play_for_widget (this, 0, Canberra.PROP_EVENT_ID, "alarm-clock-elapsed");
        }

        private void load_config () {
            if (!FileUtils.test (config_path, FileTest.IS_REGULAR)) {
                worlds.add (new WorldEntry ("Local Time", "Local"));
                worlds.add (new WorldEntry ("London", "Europe/London"));
                worlds.add (new WorldEntry ("New York", "America/New_York"));
                worlds.add (new WorldEntry ("Tokyo", "Asia/Tokyo"));
                return;
            }
            try {
                var parser = new Json.Parser ();
                parser.load_from_file (config_path);
                var root = parser.get_root ().get_object ();
                if (root.has_member ("worlds")) {
                    foreach (var el in root.get_array_member ("worlds").get_elements ()) {
                        var o = el.get_object ();
                        worlds.add (new WorldEntry (o.get_string_member ("label"), o.get_string_member ("tz")));
                    }
                }
                if (root.has_member ("alarms")) {
                    foreach (var el in root.get_array_member ("alarms").get_elements ()) {
                        var o = el.get_object ();
                        alarms.add (new AlarmEntry (
                            o.get_string_member ("label"),
                            (int) o.get_int_member ("hour"),
                            (int) o.get_int_member ("minute"),
                            o.get_boolean_member ("enabled")
                        ));
                    }
                }
            } catch (Error e) {}
        }

        private void save_config () {
            var b = new Json.Builder ();
            b.begin_object ();
            b.set_member_name ("worlds");
            b.begin_array ();
            for (uint i = 0; i < worlds.length; i++) {
                b.begin_object ();
                b.set_member_name ("label"); b.add_string_value (worlds[i].label);
                b.set_member_name ("tz"); b.add_string_value (worlds[i].tz_id);
                b.end_object ();
            }
            b.end_array ();
            b.set_member_name ("alarms");
            b.begin_array ();
            for (uint i = 0; i < alarms.length; i++) {
                b.begin_object ();
                b.set_member_name ("label"); b.add_string_value (alarms[i].label);
                b.set_member_name ("hour"); b.add_int_value (alarms[i].hour);
                b.set_member_name ("minute"); b.add_int_value (alarms[i].minute);
                b.set_member_name ("enabled"); b.add_boolean_value (alarms[i].enabled);
                b.end_object ();
            }
            b.end_array ();
            b.end_object ();

            var gen = new Json.Generator ();
            gen.pretty = true;
            gen.set_root (b.get_root ());
            try { gen.to_file (config_path); } catch (Error e) {}
        }
    }

    public class ClockApp : Gtk.Application {
        private string? start_tab = null;
        public ClockApp (string? tab) {
            Object (application_id: "org.unity78.Clock", flags: ApplicationFlags.FLAGS_NONE);
            start_tab = tab;
        }
        protected override void activate () {
            var win = new ClockWindow (this, start_tab);
            win.show_all ();
        }
    }

    public static int main (string[] args) {
        string? tab = null;
        for (int i = 1; i < args.length; i++) {
            if (args[i] == "--tab" && i + 1 < args.length) tab = args[i + 1];
        }
        var app = new ClockApp (tab);
        return app.run ({ args[0] });
    }
}
