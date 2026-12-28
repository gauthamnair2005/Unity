/*
 * Unity 7.8 Calculator — Native GTK3 Basic, Scientific & Programmer Calculator
 * Recursive-descent parser, live history tape, Unity Global Menu / HUD support, Wayland/Mir ready.
 */

using Gtk;
using Gdk;
using GLib;

namespace UnityCalc {

    private errordomain CalcError {
        SYNTAX,
        MATH
    }

    private class Parser {
        private string src;
        private int pos = 0;
        private bool deg_mode;

        public Parser (string input, bool deg_mode) {
            this.src = input
                .replace ("×", "*")
                .replace ("÷", "/")
                .replace ("−", "-")
                .replace ("π", "pi")
                .replace ("√", "sqrt");
            this.deg_mode = deg_mode;
        }

        public double evaluate () throws CalcError {
            double v = parse_expr ();
            skip_ws ();
            if (pos < src.length) throw new CalcError.SYNTAX ("Unexpected token");
            if (v.is_nan () || v.is_infinity () != 0) throw new CalcError.MATH ("Math error");
            return v;
        }

        private void skip_ws () {
            while (pos < src.length && src[pos].isspace ()) pos++;
        }

        private double parse_expr () throws CalcError {
            double left = parse_term ();
            while (true) {
                skip_ws ();
                if (pos >= src.length) break;
                char c = src[pos];
                if (c == '+') { pos++; left += parse_term (); }
                else if (c == '-') { pos++; left -= parse_term (); }
                else break;
            }
            return left;
        }

        private double parse_term () throws CalcError {
            double left = parse_power ();
            while (true) {
                skip_ws ();
                if (pos >= src.length) break;
                char c = src[pos];
                if (c == '*') { pos++; left *= parse_power (); }
                else if (c == '/') {
                    pos++;
                    double r = parse_power ();
                    if (r == 0.0) throw new CalcError.MATH ("Division by zero");
                    left /= r;
                } else if (c == '%') {
                    pos++;
                    double r = parse_power ();
                    if (r == 0.0) throw new CalcError.MATH ("Modulo by zero");
                    left = Math.fmod (left, r);
                } else if (c == '(' || c.isalpha ()) {
                    /* Implicit multiplication, e.g. 2pi or 3(4+5) */
                    left *= parse_power ();
                } else break;
            }
            return left;
        }

        private double parse_power () throws CalcError {
            double base_val = parse_unary ();
            skip_ws ();
            if (pos < src.length && src[pos] == '^') {
                pos++;
                double exp = parse_power ();
                return Math.pow (base_val, exp);
            }
            return base_val;
        }

        private double parse_unary () throws CalcError {
            skip_ws ();
            if (pos < src.length && src[pos] == '+') { pos++; return parse_unary (); }
            if (pos < src.length && src[pos] == '-') { pos++; return -parse_unary (); }
            return parse_postfix ();
        }

        private double parse_postfix () throws CalcError {
            double v = parse_primary ();
            while (true) {
                skip_ws ();
                if (pos < src.length && src[pos] == '!') {
                    pos++;
                    if (v < 0 || v > 170 || Math.floor (v) != v) throw new CalcError.MATH ("Invalid factorial");
                    double f = 1.0;
                    for (int i = 2; i <= (int) v; i++) f *= i;
                    v = f;
                } else break;
            }
            return v;
        }

        private double parse_primary () throws CalcError {
            skip_ws ();
            if (pos >= src.length) throw new CalcError.SYNTAX ("Unexpected end");

            if (src[pos] == '(') {
                pos++;
                double v = parse_expr ();
                skip_ws ();
                if (pos >= src.length || src[pos] != ')') throw new CalcError.SYNTAX ("Missing ')'");
                pos++;
                return v;
            }

            /* Hex literal 0x... */
            if (pos + 2 < src.length && src[pos] == '0' && (src[pos + 1] == 'x' || src[pos + 1] == 'X')) {
                int start = pos;
                pos += 2;
                while (pos < src.length && src[pos].isxdigit ()) pos++;
                uint64 val = 0;
                uint64.try_parse (src.substring (start, pos - start), out val, null, 16);
                return (double) val;
            }

            /* Number */
            if (src[pos].isdigit () || src[pos] == '.') {
                int start = pos;
                while (pos < src.length && (src[pos].isdigit () || src[pos] == '.')) pos++;
                if (pos < src.length && (src[pos] == 'e' || src[pos] == 'E')) {
                    pos++;
                    if (pos < src.length && (src[pos] == '+' || src[pos] == '-')) pos++;
                    while (pos < src.length && src[pos].isdigit ()) pos++;
                }
                double val;
                if (!double.try_parse (src.substring (start, pos - start), out val))
                    throw new CalcError.SYNTAX ("Invalid number");
                return val;
            }

            /* Identifier: constant or function */
            if (src[pos].isalpha ()) {
                int start = pos;
                while (pos < src.length && (src[pos].isalnum () || src[pos] == '_')) pos++;
                string id = src.substring (start, pos - start).down ();
                if (id == "pi") return Math.PI;
                if (id == "e") return Math.E;

                skip_ws ();
                double arg;
                if (pos < src.length && src[pos] == '(') {
                    pos++;
                    arg = parse_expr ();
                    skip_ws ();
                    if (pos >= src.length || src[pos] != ')') throw new CalcError.SYNTAX ("Missing ')'");
                    pos++;
                } else {
                    arg = parse_unary ();
                }

                double rad = deg_mode ? (arg * Math.PI / 180.0) : arg;
                switch (id) {
                    case "sin": return Math.sin (rad);
                    case "cos": return Math.cos (rad);
                    case "tan": return Math.tan (rad);
                    case "asin": return deg_mode ? Math.asin (arg) * 180.0 / Math.PI : Math.asin (arg);
                    case "acos": return deg_mode ? Math.acos (arg) * 180.0 / Math.PI : Math.acos (arg);
                    case "atan": return deg_mode ? Math.atan (arg) * 180.0 / Math.PI : Math.atan (arg);
                    case "sqrt":
                        if (arg < 0) throw new CalcError.MATH ("Negative sqrt");
                        return Math.sqrt (arg);
                    case "ln":
                        if (arg <= 0) throw new CalcError.MATH ("Domain error");
                        return Math.log (arg);
                    case "log":
                        if (arg <= 0) throw new CalcError.MATH ("Domain error");
                        return Math.log10 (arg);
                    case "exp": return Math.exp (arg);
                    case "abs": return Math.fabs (arg);
                    default: throw new CalcError.SYNTAX (@"Unknown function '$id'");
                }
            }

            throw new CalcError.SYNTAX ("Invalid character");
        }
    }

    public class CalcWindow : Gtk.ApplicationWindow {
        private Gtk.Entry expr_entry;
        private Gtk.Label result_label;
        private Gtk.ListBox history_list;
        private Gtk.Stack keypad_stack;
        private Gtk.ToggleButton deg_btn;

        /* Programmer readouts */
        private Gtk.Label lbl_hex;
        private Gtk.Label lbl_dec;
        private Gtk.Label lbl_oct;
        private Gtk.Label lbl_bin;
        private int64 prog_val = 0;

        private bool deg_mode = true;

        public CalcWindow (Gtk.Application app, string? start_mode = null) {
            Object (application: app, title: "Calculator");
            set_default_size (420, 560);
            set_icon_name ("accessories-calculator");

            build_ui ();
            if (start_mode != null) keypad_stack.set_visible_child_name (start_mode);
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

            var root = new Gtk.Box (Gtk.Orientation.VERTICAL, 0);
            add (root);

            /* Classic Unity Global Menu */
            var mb = new Gtk.MenuBar ();
            var m_calc = new Gtk.Menu ();
            var mi_calc = new Gtk.MenuItem.with_mnemonic ("_Calculator");
            mi_calc.set_submenu (m_calc);
            var mi_clr = new Gtk.MenuItem.with_mnemonic ("Clear _History");
            mi_clr.activate.connect (() => {
                foreach (var c in history_list.get_children ()) history_list.remove (c);
            });
            m_calc.append (mi_clr);
            m_calc.append (new Gtk.SeparatorMenuItem ());
            var mi_q = new Gtk.MenuItem.with_mnemonic ("_Quit");
            mi_q.activate.connect (() => close ());
            m_calc.append (mi_q);
            mb.append (mi_calc);

            var m_mode = new Gtk.Menu ();
            var mi_mode = new Gtk.MenuItem.with_mnemonic ("_Mode");
            mi_mode.set_submenu (m_mode);
            string[,] modes = { { "_Basic", "basic" }, { "_Scientific", "scientific" }, { "_Programmer", "programmer" } };
            for (int i = 0; i < 3; i++) {
                string mn = modes[i, 1];
                var mi = new Gtk.MenuItem.with_mnemonic (modes[i, 0]);
                mi.activate.connect (() => keypad_stack.set_visible_child_name (mn));
                m_mode.append (mi);
            }
            mb.append (mi_mode);

            var m_help = new Gtk.Menu ();
            var mi_help = new Gtk.MenuItem.with_mnemonic ("_Help");
            mi_help.set_submenu (m_help);
            var mi_ab = new Gtk.MenuItem.with_mnemonic ("_About Calculator");
            mi_ab.activate.connect (() => {
                var dlg = new Gtk.AboutDialog ();
                dlg.transient_for = this;
                dlg.program_name = "Calculator";
                dlg.version = "7.8.0";
                dlg.comments = "Basic, Scientific & Programmer Calculator";
                dlg.logo_icon_name = "accessories-calculator";
                dlg.run ();
                dlg.destroy ();
            });
            m_help.append (mi_ab);
            mb.append (mi_help);
            root.pack_start (mb, false, false, 0);

            /* Mode bar */
            keypad_stack = new Gtk.Stack ();
            keypad_stack.transition_type = Gtk.StackTransitionType.CROSSFADE;
            keypad_stack.transition_duration = 120;

            var top_bar = new Gtk.Box (Gtk.Orientation.HORIZONTAL, 8);
            top_bar.margin = 6;
            var sw = new Gtk.StackSwitcher ();
            sw.stack = keypad_stack;
            top_bar.pack_start (sw, true, true, 0);

            deg_btn = new Gtk.ToggleButton.with_label ("DEG");
            deg_btn.active = true;
            deg_btn.tooltip_text = "Toggle Degrees / Radians";
            deg_btn.toggled.connect (() => {
                deg_mode = deg_btn.active;
                deg_btn.label = deg_mode ? "DEG" : "RAD";
            });
            top_bar.pack_end (deg_btn, false, false, 0);
            root.pack_start (top_bar, false, false, 0);

            /* History Tape */
            history_list = new Gtk.ListBox ();
            history_list.selection_mode = Gtk.SelectionMode.NONE;
            var h_scroll = new Gtk.ScrolledWindow (null, null);
            h_scroll.set_policy (Gtk.PolicyType.NEVER, Gtk.PolicyType.AUTOMATIC);
            h_scroll.set_size_request (-1, 88);
            h_scroll.add (history_list);
            root.pack_start (h_scroll, true, true, 0);
            root.pack_start (new Gtk.Separator (Gtk.Orientation.HORIZONTAL), false, false, 0);

            /* Display Entry & Live Result */
            var disp_box = new Gtk.Box (Gtk.Orientation.VERTICAL, 4);
            disp_box.margin = 10;
            expr_entry = new Gtk.Entry ();
            expr_entry.xalign = 1.0f;
            expr_entry.get_style_context ().add_class ("calc-entry");
            expr_entry.placeholder_text = "0";
            expr_entry.activate.connect (() => evaluate_now ());
            expr_entry.changed.connect (() => preview_result ());
            expr_entry.key_press_event.connect ((ev) => {
                if (ev.keyval == Gdk.Key.Escape) {
                    expr_entry.set_text ("");
                    result_label.label = "";
                    return true;
                }
                return false;
            });
            disp_box.pack_start (expr_entry, false, false, 0);

            result_label = new Gtk.Label ("");
            result_label.halign = Gtk.Align.END;
            result_label.get_style_context ().add_class ("calc-result");
            disp_box.pack_start (result_label, false, false, 0);
            root.pack_start (disp_box, false, false, 0);

            keypad_stack.add_titled (build_basic_pad (), "basic", "Basic");
            keypad_stack.add_titled (build_sci_pad (), "scientific", "Scientific");
            keypad_stack.add_titled (build_prog_pad (), "programmer", "Programmer");
            root.pack_start (keypad_stack, false, false, 0);
        }

        private Gtk.Button make_btn (string label, string insert_text, bool is_eq = false) {
            var b = new Gtk.Button.with_label (label);
            b.get_style_context ().add_class ("calc-btn");
            if (is_eq) b.get_style_context ().add_class ("calc-eq");
            b.clicked.connect (() => {
                if (insert_text == "=") evaluate_now ();
                else if (insert_text == "CLEAR") {
                    expr_entry.set_text ("");
                    result_label.label = "";
                } else if (insert_text == "BS") {
                    string t = expr_entry.get_text ();
                    if (t.length > 0) expr_entry.set_text (t.substring (0, t.length - 1));
                } else if (insert_text == "NEG") {
                    string t = expr_entry.get_text ();
                    if (t.has_prefix ("-")) expr_entry.set_text (t.substring (1));
                    else expr_entry.set_text ("-" + t);
                } else {
                    expr_entry.set_text (expr_entry.get_text () + insert_text);
                }
                expr_entry.grab_focus ();
                expr_entry.set_position (-1);
            });
            return b;
        }

        private Gtk.Widget build_basic_pad () {
            var g = new Gtk.Grid ();
            g.row_spacing = 5; g.column_spacing = 5; g.margin = 10;
            g.row_homogeneous = true; g.column_homogeneous = true;

            string[,] keys = {
                { "C", "CLEAR" }, { "(", "(" }, { ")", ")" }, { "⌫", "BS" },
                { "√", "sqrt(" }, { "x²", "^2" }, { "%", "%" }, { "÷", "÷" },
                { "7", "7" }, { "8", "8" }, { "9", "9" }, { "×", "×" },
                { "4", "4" }, { "5", "5" }, { "6", "6" }, { "−", "−" },
                { "1", "1" }, { "2", "2" }, { "3", "3" }, { "+", "+" },
                { "±", "NEG" }, { "0", "0" }, { ".", "." }, { "=", "=" }
            };
            for (int i = 0; i < keys.length[0]; i++) {
                g.attach (make_btn (keys[i, 0], keys[i, 1], keys[i, 1] == "="), i % 4, i / 4, 1, 1);
            }
            return g;
        }

        private Gtk.Widget build_sci_pad () {
            var g = new Gtk.Grid ();
            g.row_spacing = 5; g.column_spacing = 5; g.margin = 10;
            g.row_homogeneous = true; g.column_homogeneous = true;

            string[,] keys = {
                { "sin", "sin(" }, { "cos", "cos(" }, { "tan", "tan(" }, { "π", "π" }, { "C", "CLEAR" },
                { "asin", "asin(" }, { "acos", "acos(" }, { "atan", "atan(" }, { "e", "e" }, { "⌫", "BS" },
                { "ln", "ln(" }, { "log", "log(" }, { "xʸ", "^" }, { "n!", "!" }, { "÷", "÷" },
                { "√", "sqrt(" }, { "7", "7" }, { "8", "8" }, { "9", "9" }, { "×", "×" },
                { "(", "(" }, { "4", "4" }, { "5", "5" }, { "6", "6" }, { "−", "−" },
                { ")", ")" }, { "1", "1" }, { "2", "2" }, { "3", "3" }, { "+", "+" },
                { "abs", "abs(" }, { "±", "NEG" }, { "0", "0" }, { ".", "." }, { "=", "=" }
            };
            for (int i = 0; i < keys.length[0]; i++) {
                g.attach (make_btn (keys[i, 0], keys[i, 1], keys[i, 1] == "="), i % 5, i / 5, 1, 1);
            }
            return g;
        }

        private Gtk.Widget build_prog_pad () {
            var box = new Gtk.Box (Gtk.Orientation.VERTICAL, 6);
            box.margin = 10;

            lbl_hex = new Gtk.Label ("HEX: 0"); lbl_hex.halign = Gtk.Align.START; lbl_hex.get_style_context ().add_class ("prog-readout");
            lbl_dec = new Gtk.Label ("DEC: 0"); lbl_dec.halign = Gtk.Align.START; lbl_dec.get_style_context ().add_class ("prog-readout");
            lbl_oct = new Gtk.Label ("OCT: 0"); lbl_oct.halign = Gtk.Align.START; lbl_oct.get_style_context ().add_class ("prog-readout");
            lbl_bin = new Gtk.Label ("BIN: 0"); lbl_bin.halign = Gtk.Align.START; lbl_bin.get_style_context ().add_class ("prog-readout");
            lbl_bin.ellipsize = Pango.EllipsizeMode.START;
            box.pack_start (lbl_hex, false, false, 0);
            box.pack_start (lbl_dec, false, false, 0);
            box.pack_start (lbl_oct, false, false, 0);
            box.pack_start (lbl_bin, false, false, 0);

            var g = new Gtk.Grid ();
            g.row_spacing = 5; g.column_spacing = 5;
            g.row_homogeneous = true; g.column_homogeneous = true;

            string[,] keys = {
                { "A", "A" }, { "B", "B" }, { "C", "C" }, { "D", "D" }, { "E", "E" }, { "F", "F" },
                { "0x", "0x" }, { "7", "7" }, { "8", "8" }, { "9", "9" }, { "⌫", "BS" }, { "CLR", "CLEAR" },
                { "<<", "*2^" }, { "4", "4" }, { "5", "5" }, { "6", "6" }, { "×", "×" }, { "÷", "÷" },
                { ">>", "/2^" }, { "1", "1" }, { "2", "2" }, { "3", "3" }, { "+", "+" }, { "−", "−" },
                { "(", "(" }, { ")", ")" }, { "0", "0" }, { "%", "%" }, { "±", "NEG" }, { "=", "=" }
            };
            for (int i = 0; i < keys.length[0]; i++) {
                g.attach (make_btn (keys[i, 0], keys[i, 1], keys[i, 1] == "="), i % 6, i / 6, 1, 1);
            }
            box.pack_start (g, true, true, 0);
            return box;
        }

        private string format_num (double v) {
            if (Math.fabs (v - Math.round (v)) < 1e-11 && Math.fabs (v) < 1e15) {
                return "%.0f".printf (v);
            }
            string s = "%.10g".printf (v);
            return s;
        }

        private void update_prog_readouts (double v) {
            prog_val = (int64) Math.round (v);
            lbl_hex.label = "HEX: 0x%llX".printf ((uint64) prog_val);
            lbl_dec.label = "DEC: %lld".printf (prog_val);
            lbl_oct.label = "OCT: 0%llo".printf ((uint64) prog_val);

            uint64 u = (uint64) prog_val;
            if (u == 0) {
                lbl_bin.label = "BIN: 0";
            } else {
                var sb = new StringBuilder ();
                bool started = false;
                for (int b = 63; b >= 0; b--) {
                    bool bit = ((u >> b) & 1) != 0;
                    if (bit) started = true;
                    if (started) {
                        sb.append_c (bit ? '1' : '0');
                        if (b > 0 && b % 4 == 0) sb.append_c (' ');
                    }
                }
                lbl_bin.label = @"BIN: $(sb.str)";
            }
        }

        private void preview_result () {
            string txt = expr_entry.get_text ().strip ();
            if (txt.length == 0) {
                result_label.label = "";
                return;
            }
            try {
                var p = new Parser (txt, deg_mode);
                double val = p.evaluate ();
                result_label.label = @"= $(format_num (val))";
                update_prog_readouts (val);
            } catch (CalcError e) {
                result_label.label = "";
            }
        }

        private void evaluate_now () {
            string txt = expr_entry.get_text ().strip ();
            if (txt.length == 0) return;
            try {
                var p = new Parser (txt, deg_mode);
                double val = p.evaluate ();
                string formatted = format_num (val);
                update_prog_readouts (val);

                var btn = new Gtk.Button.with_label (@"$txt  =  $formatted");
                btn.relief = Gtk.ReliefStyle.NONE;
                btn.halign = Gtk.Align.END;
                btn.clicked.connect (() => {
                    expr_entry.set_text (formatted);
                    expr_entry.set_position (-1);
                });
                history_list.add (btn);
                history_list.show_all ();

                expr_entry.set_text (formatted);
                expr_entry.set_position (-1);
                result_label.label = "";
            } catch (CalcError e) {
                result_label.label = e.message;
            }
        }
    }

    public class CalcApp : Gtk.Application {
        private string? start_mode = null;
        public CalcApp (string? mode) {
            Object (application_id: "org.unity78.Calculator", flags: ApplicationFlags.FLAGS_NONE);
            start_mode = mode;
        }
        protected override void activate () {
            var win = new CalcWindow (this, start_mode);
            win.show_all ();
        }
    }

    public static int main (string[] args) {
        string? mode = null;
        for (int i = 1; i < args.length; i++) {
            if (args[i] == "--mode" && i + 1 < args.length) mode = args[i + 1];
        }
        var app = new CalcApp (mode);
        return app.run ({ args[0] });
    }
}
