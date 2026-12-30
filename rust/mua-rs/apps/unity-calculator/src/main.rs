//! Calculator (`unity-calculator`) — Native Rust Modern Unity App (MUA)
//! Standard + Scientific + Programmer + Live Currency Converter + Unit Converter.
//! Powered by `mua-sdk` with Chameleon Gaussian-blurred frosted glass & Unity Global Menu.

use mua_sdk::prelude::*;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::f64::consts::{E, PI};
use std::rc::Rc;
use std::sync::mpsc;
use std::time::Duration;

// ---------------------------------------------------------------------------
// Recursive-descent math expression evaluator (Standard + Scientific)
// ---------------------------------------------------------------------------

struct ExprParser<'a> {
    src: &'a [u8],
    pos: usize,
    use_deg: bool,
}

impl<'a> ExprParser<'a> {
    fn new(input: &'a str, use_deg: bool) -> Self {
        Self {
            src: input.as_bytes(),
            pos: 0,
            use_deg,
        }
    }

    fn skip_ws(&mut self) {
        while self.pos < self.src.len() && self.src[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip_ws();
        self.src.get(self.pos).copied()
    }

    fn eval(mut self) -> Result<f64, String> {
        let v = self.parse_add()?;
        self.skip_ws();
        if self.pos < self.src.len() {
            return Err("Unexpected token".into());
        }
        if !v.is_finite() {
            return Err("Math error".into());
        }
        Ok(v)
    }

    fn parse_add(&mut self) -> Result<f64, String> {
        let mut lhs = self.parse_mul()?;
        while let Some(c) = self.peek() {
            match c {
                b'+' => {
                    self.pos += 1;
                    lhs += self.parse_mul()?;
                }
                b'-' => {
                    self.pos += 1;
                    lhs -= self.parse_mul()?;
                }
                _ => break,
            }
        }
        Ok(lhs)
    }

    fn parse_mul(&mut self) -> Result<f64, String> {
        let mut lhs = self.parse_pow()?;
        while let Some(c) = self.peek() {
            match c {
                b'*' => {
                    self.pos += 1;
                    lhs *= self.parse_pow()?;
                }
                b'/' => {
                    self.pos += 1;
                    let rhs = self.parse_pow()?;
                    if rhs == 0.0 {
                        return Err("Division by zero".into());
                    }
                    lhs /= rhs;
                }
                b'%' => {
                    self.pos += 1;
                    let rhs = self.parse_pow()?;
                    if rhs == 0.0 {
                        return Err("Modulo by zero".into());
                    }
                    lhs %= rhs;
                }
                _ => break,
            }
        }
        Ok(lhs)
    }

    fn parse_pow(&mut self) -> Result<f64, String> {
        let base = self.parse_unary()?;
        if self.peek() == Some(b'^') {
            self.pos += 1;
            let exp = self.parse_pow()?;
            Ok(base.powf(exp))
        } else {
            Ok(base)
        }
    }

    fn parse_unary(&mut self) -> Result<f64, String> {
        match self.peek() {
            Some(b'+') => {
                self.pos += 1;
                self.parse_unary()
            }
            Some(b'-') => {
                self.pos += 1;
                Ok(-self.parse_unary()?)
            }
            _ => self.parse_postfix(),
        }
    }

    fn parse_postfix(&mut self) -> Result<f64, String> {
        let mut v = self.parse_primary()?;
        while self.peek() == Some(b'!') {
            self.pos += 1;
            v = factorial(v)?;
        }
        Ok(v)
    }

    fn parse_primary(&mut self) -> Result<f64, String> {
        self.skip_ws();
        let Some(&c) = self.src.get(self.pos) else {
            return Err("Incomplete expression".into());
        };
        if c == b'(' {
            self.pos += 1;
            let v = self.parse_add()?;
            if self.peek() != Some(b')') {
                return Err("Missing ')'".into());
            }
            self.pos += 1;
            return Ok(v);
        }
        if c.is_ascii_digit() || c == b'.' {
            let start = self.pos;
            while self.pos < self.src.len()
                && (self.src[self.pos].is_ascii_digit() || self.src[self.pos] == b'.')
            {
                self.pos += 1;
            }
            if self.pos < self.src.len()
                && (self.src[self.pos] == b'e' || self.src[self.pos] == b'E')
            {
                let save = self.pos;
                self.pos += 1;
                if self.pos < self.src.len()
                    && (self.src[self.pos] == b'+' || self.src[self.pos] == b'-')
                {
                    self.pos += 1;
                }
                let d_start = self.pos;
                while self.pos < self.src.len() && self.src[self.pos].is_ascii_digit() {
                    self.pos += 1;
                }
                if self.pos == d_start {
                    self.pos = save;
                }
            }
            let s = std::str::from_utf8(&self.src[start..self.pos]).map_err(|_| "Bad number")?;
            return s.parse::<f64>().map_err(|_| format!("Invalid number: {s}"));
        }
        if c.is_ascii_alphabetic() {
            let start = self.pos;
            while self.pos < self.src.len()
                && (self.src[self.pos].is_ascii_alphanumeric() || self.src[self.pos] == b'_')
            {
                self.pos += 1;
            }
            let ident = std::str::from_utf8(&self.src[start..self.pos])
                .unwrap_or("")
                .to_lowercase();
            match ident.as_str() {
                "pi" => return Ok(PI),
                "e" => return Ok(E),
                _ => {}
            }
            if self.peek() != Some(b'(') {
                return Err(format!("Unknown symbol: {ident}"));
            }
            self.pos += 1;
            let arg = self.parse_add()?;
            if self.peek() != Some(b')') {
                return Err("Missing ')'".into());
            }
            self.pos += 1;
            let rad = if self.use_deg { arg.to_radians() } else { arg };
            return match ident.as_str() {
                "sin" => Ok(rad.sin()),
                "cos" => Ok(rad.cos()),
                "tan" => Ok(rad.tan()),
                "asin" => {
                    let r = arg.asin();
                    Ok(if self.use_deg { r.to_degrees() } else { r })
                }
                "acos" => {
                    let r = arg.acos();
                    Ok(if self.use_deg { r.to_degrees() } else { r })
                }
                "atan" => {
                    let r = arg.atan();
                    Ok(if self.use_deg { r.to_degrees() } else { r })
                }
                "sinh" => Ok(arg.sinh()),
                "cosh" => Ok(arg.cosh()),
                "tanh" => Ok(arg.tanh()),
                "sqrt" => {
                    if arg < 0.0 {
                        Err("Negative sqrt".into())
                    } else {
                        Ok(arg.sqrt())
                    }
                }
                "cbrt" => Ok(arg.cbrt()),
                "ln" => {
                    if arg <= 0.0 {
                        Err("Domain error".into())
                    } else {
                        Ok(arg.ln())
                    }
                }
                "log" | "log10" => {
                    if arg <= 0.0 {
                        Err("Domain error".into())
                    } else {
                        Ok(arg.log10())
                    }
                }
                "log2" => {
                    if arg <= 0.0 {
                        Err("Domain error".into())
                    } else {
                        Ok(arg.log2())
                    }
                }
                "abs" => Ok(arg.abs()),
                "exp" => Ok(arg.exp()),
                "floor" => Ok(arg.floor()),
                "ceil" => Ok(arg.ceil()),
                "fact" => factorial(arg),
                _ => Err(format!("Unknown function: {ident}")),
            };
        }
        Err("Syntax error".into())
    }
}

fn factorial(n: f64) -> Result<f64, String> {
    if n < 0.0 || n > 170.0 || n.fract().abs() > 1e-12 {
        return Err("Invalid factorial".into());
    }
    let mut acc = 1.0_f64;
    for k in 2..=(n.round() as u64) {
        acc *= k as f64;
    }
    Ok(acc)
}

fn evaluate_expr(raw: &str, use_deg: bool) -> Result<f64, String> {
    let cleaned = raw
        .replace('×', "*")
        .replace('÷', "/")
        .replace('−', "-")
        .replace('π', "pi")
        .replace('√', "sqrt");
    // Auto-close unmatched parentheses for ergonomics
    let open = cleaned.chars().filter(|&c| c == '(').count();
    let close = cleaned.chars().filter(|&c| c == ')').count();
    let mut expr = cleaned;
    for _ in close..open {
        expr.push(')');
    }
    ExprParser::new(&expr, use_deg).eval()
}

fn format_number(v: f64) -> String {
    if v == 0.0 {
        return "0".to_string();
    }
    let abs = v.abs();
    if abs >= 1e12 || (abs > 0.0 && abs < 1e-7) {
        format!("{v:.8e}")
    } else {
        let s = format!("{v:.10}");
        let trimmed = s.trim_end_matches('0').trim_end_matches('.');
        if trimmed == "-0" {
            "0".to_string()
        } else {
            trimmed.to_string()
        }
    }
}

// ---------------------------------------------------------------------------
// Currency & Unit Data
// ---------------------------------------------------------------------------

const CURRENCIES: &[(&str, &str, f64)] = &[
    ("USD", "US Dollar ($)", 1.0),
    ("EUR", "Euro (€)", 0.92),
    ("GBP", "British Pound (£)", 0.79),
    ("INR", "Indian Rupee (₹)", 83.5),
    ("JPY", "Japanese Yen (¥)", 155.0),
    ("CAD", "Canadian Dollar (C$)", 1.37),
    ("AUD", "Australian Dollar (A$)", 1.52),
    ("CHF", "Swiss Franc (Fr)", 0.89),
    ("CNY", "Chinese Yuan (¥)", 7.24),
    ("SGD", "Singapore Dollar (S$)", 1.35),
    ("AED", "UAE Dirham (د.إ)", 3.67),
    ("BRL", "Brazilian Real (R$)", 5.15),
    ("KRW", "South Korean Won (₩)", 1370.0),
    ("MXN", "Mexican Peso (Mex$)", 17.1),
    ("SEK", "Swedish Krona (kr)", 10.65),
    ("NOK", "Norwegian Krone (kr)", 10.85),
    ("NZD", "New Zealand Dollar (NZ$)", 1.66),
    ("ZAR", "South African Rand (R)", 18.4),
];

fn fallback_rates() -> HashMap<String, f64> {
    CURRENCIES
        .iter()
        .map(|&(code, _, rate)| (code.to_string(), rate))
        .collect()
}

fn fetch_live_rates() -> Option<(HashMap<String, f64>, String)> {
    let body = curl_get("https://open.er-api.com/v6/latest/USD", 8)?;
    let val: serde_json::Value = serde_json::from_str(&body).ok()?;
    let rates_obj = val.get("rates")?.as_object()?;
    let mut map = HashMap::new();
    for (k, v) in rates_obj {
        if let Some(f) = v.as_f64() {
            map.insert(k.clone(), f);
        }
    }
    if map.is_empty() {
        return None;
    }
    let updated = val
        .get("time_last_update_utc")
        .and_then(|v| v.as_str())
        .unwrap_or("Live")
        .to_string();
    Some((map, updated))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum UnitCategory {
    Length,
    Weight,
    Temperature,
    Data,
}

fn category_units(cat: UnitCategory) -> &'static [(&'static str, &'static str, f64)] {
    match cat {
        UnitCategory::Length => &[
            ("m", "Meters (m)", 1.0),
            ("km", "Kilometers (km)", 1000.0),
            ("cm", "Centimeters (cm)", 0.01),
            ("mm", "Millimeters (mm)", 0.001),
            ("mi", "Miles (mi)", 1609.344),
            ("yd", "Yards (yd)", 0.9144),
            ("ft", "Feet (ft)", 0.3048),
            ("in", "Inches (in)", 0.0254),
        ],
        UnitCategory::Weight => &[
            ("kg", "Kilograms (kg)", 1.0),
            ("g", "Grams (g)", 0.001),
            ("mg", "Milligrams (mg)", 0.000001),
            ("lb", "Pounds (lb)", 0.45359237),
            ("oz", "Ounces (oz)", 0.0283495231),
            ("t", "Metric Tonnes (t)", 1000.0),
        ],
        UnitCategory::Temperature => &[
            ("C", "Celsius (°C)", 1.0),
            ("F", "Fahrenheit (°F)", 1.0),
            ("K", "Kelvin (K)", 1.0),
        ],
        UnitCategory::Data => &[
            ("B", "Bytes (B)", 1.0),
            ("KB", "Kilobytes (10³ B)", 1_000.0),
            ("MB", "Megabytes (10⁶ B)", 1_000_000.0),
            ("GB", "Gigabytes (10⁹ B)", 1_000_000_000.0),
            ("TB", "Terabytes (10¹² B)", 1_000_000_000_000.0),
            ("KiB", "Kibibytes (2¹⁰ B)", 1024.0),
            ("MiB", "Mebibytes (2²⁰ B)", 1_048_576.0),
            ("GiB", "Gibibytes (2³⁰ B)", 1_073_741_824.0),
        ],
    }
}

fn convert_unit(cat: UnitCategory, val: f64, from: &str, to: &str) -> f64 {
    if cat == UnitCategory::Temperature {
        let c = match from {
            "F" => (val - 32.0) * 5.0 / 9.0,
            "K" => val - 273.15,
            _ => val,
        };
        return match to {
            "F" => c * 9.0 / 5.0 + 32.0,
            "K" => c + 273.15,
            _ => c,
        };
    }
    let units = category_units(cat);
    let f_mul = units.iter().find(|u| u.0 == from).map(|u| u.2).unwrap_or(1.0);
    let t_mul = units.iter().find(|u| u.0 == to).map(|u| u.2).unwrap_or(1.0);
    val * f_mul / t_mul
}

// ---------------------------------------------------------------------------
// Application State
// ---------------------------------------------------------------------------

struct CalcState {
    win: Rc<MuaWindow>,
    stack: gtk::Stack,
    lens_bar: MuaLensBar,
    active_mode: RefCell<String>,

    // Standard / Scientific shared calculator engine
    expr: RefCell<String>,
    last_result: RefCell<String>,
    just_evaluated: Cell<bool>,
    use_deg: Cell<bool>,
    history: RefCell<Vec<(String, String)>>,

    std_expr_lbl: gtk::Label,
    std_val_lbl: gtk::Label,
    sci_expr_lbl: gtk::Label,
    sci_val_lbl: gtk::Label,
    deg_btn: gtk::Button,
    history_box: gtk::Box,

    // Programmer mode
    prog_val: Cell<i64>,
    prog_base: Cell<u32>,
    prog_op: RefCell<Option<(i64, String)>>,
    prog_fresh: Cell<bool>,
    prog_hex_lbl: gtk::Label,
    prog_dec_lbl: gtk::Label,
    prog_oct_lbl: gtk::Label,
    prog_bin_lbl: gtk::Label,
    prog_main_lbl: gtk::Label,
    prog_hex_btns: RefCell<Vec<gtk::Button>>,
    prog_dec_btns: RefCell<Vec<gtk::Button>>,
    prog_oct_btns: RefCell<Vec<gtk::Button>>,

    // Currency mode
    rates: RefCell<HashMap<String, f64>>,
    cur_amount: gtk::Entry,
    cur_from: gtk::ComboBoxText,
    cur_to: gtk::ComboBoxText,
    cur_result_lbl: gtk::Label,
    cur_status_lbl: gtk::Label,

    // Unit Converter mode
    unit_cat: Cell<UnitCategory>,
    unit_input: gtk::Entry,
    unit_from: gtk::ComboBoxText,
    unit_to: gtk::ComboBoxText,
    unit_result_lbl: gtk::Label,
}

impl CalcState {
    fn sync_displays(&self) {
        let expr_txt = self.expr.borrow().clone();
        let val_txt = if expr_txt.is_empty() {
            self.last_result.borrow().clone()
        } else {
            expr_txt.clone()
        };
        let preview = if !expr_txt.is_empty() && !self.just_evaluated.get() {
            match evaluate_expr(&expr_txt, self.use_deg.get()) {
                Ok(v) => format!("= {}", format_number(v)),
                Err(_) => String::new(),
            }
        } else {
            String::new()
        };

        let main_markup = format!(
            "<span size='28000' weight='light' font_family='Ubuntu Mono'>{}</span>",
            glib::markup_escape_text(if val_txt.is_empty() { "0" } else { &val_txt })
        );
        let sub_text = if self.just_evaluated.get() {
            self.history
                .borrow()
                .first()
                .map(|(e, _)| format!("{e} ="))
                .unwrap_or_default()
        } else {
            preview
        };

        self.std_val_lbl.set_markup(&main_markup);
        self.std_expr_lbl.set_text(&sub_text);
        self.sci_val_lbl.set_markup(&main_markup);
        self.sci_expr_lbl.set_text(&sub_text);
    }

    fn append_token(&self, tok: &str) {
        let is_op = matches!(tok, "+" | "-" | "*" | "/" | "%" | "^" | "×" | "÷" | "−");
        if self.just_evaluated.get() {
            if is_op {
                let res = self.last_result.borrow().clone();
                *self.expr.borrow_mut() = res;
            } else {
                self.expr.borrow_mut().clear();
            }
            self.just_evaluated.set(false);
        }
        self.expr.borrow_mut().push_str(tok);
        self.sync_displays();
    }

    fn backspace(&self) {
        if self.just_evaluated.get() {
            self.clear_all();
            return;
        }
        self.expr.borrow_mut().pop();
        self.sync_displays();
    }

    fn clear_all(&self) {
        self.expr.borrow_mut().clear();
        *self.last_result.borrow_mut() = "0".to_string();
        self.just_evaluated.set(false);
        self.sync_displays();
    }

    fn toggle_sign(&self) {
        let cur = self.expr.borrow().clone();
        let target = if cur.is_empty() {
            self.last_result.borrow().clone()
        } else {
            cur
        };
        if target.is_empty() || target == "0" {
            return;
        }
        let next = if let Some(stripped) = target.strip_prefix('-') {
            stripped.to_string()
        } else {
            format!("-({target})")
        };
        *self.expr.borrow_mut() = next;
        self.just_evaluated.set(false);
        self.sync_displays();
    }

    fn evaluate(self: &Rc<Self>) {
        let raw = self.expr.borrow().trim().to_string();
        if raw.is_empty() {
            return;
        }
        match evaluate_expr(&raw, self.use_deg.get()) {
            Ok(v) => {
                let formatted = format_number(v);
                *self.last_result.borrow_mut() = formatted.clone();
                *self.expr.borrow_mut() = formatted.clone();
                self.just_evaluated.set(true);
                {
                    let mut hist = self.history.borrow_mut();
                    hist.insert(0, (raw, formatted));
                    hist.truncate(30);
                }
                self.rebuild_history();
                self.sync_displays();
            }
            Err(err) => {
                self.std_expr_lbl.set_text(&err);
                self.sci_expr_lbl.set_text(&err);
                self.win.show_toast(&err, 2200);
            }
        }
    }

    fn rebuild_history(self: &Rc<Self>) {
        for ch in self.history_box.children() {
            self.history_box.remove(&ch);
        }
        let items = self.history.borrow().clone();
        if items.is_empty() {
            let lbl = gtk::Label::new(Some("No history yet"));
            lbl.style_context().add_class("mua-dim");
            lbl.set_xalign(0.0);
            self.history_box.pack_start(&lbl, false, false, 4);
        } else {
            for (expr_s, res_s) in items {
                let btn = gtk::Button::new();
                btn.style_context().add_class("mua-btn");
                let vb = gtk::Box::new(gtk::Orientation::Vertical, 1);
                let l1 = gtk::Label::new(Some(&expr_s));
                l1.set_xalign(1.0);
                l1.style_context().add_class("mua-dim");
                l1.set_ellipsize(pango::EllipsizeMode::Start);
                let l2 = gtk::Label::new(None);
                l2.set_xalign(1.0);
                l2.set_markup(&format!("<b>{}</b>", glib::markup_escape_text(&res_s)));
                vb.pack_start(&l1, false, false, 0);
                vb.pack_start(&l2, false, false, 0);
                btn.add(&vb);
                let st = self.clone();
                let val_clone = res_s.clone();
                btn.connect_clicked(move |_| {
                    st.append_token(&val_clone);
                });
                self.history_box.pack_start(&btn, false, false, 2);
            }
        }
        self.history_box.show_all();
    }

    fn copy_result(&self) {
        let mode = self.active_mode.borrow().clone();
        let text = match mode.as_str() {
            "programmer" => {
                let v = self.prog_val.get();
                match self.prog_base.get() {
                    16 => format!("{v:X}"),
                    8 => format!("{v:o}"),
                    2 => format!("{v:b}"),
                    _ => format!("{v}"),
                }
            }
            "currency" => self.cur_result_lbl.text().to_string(),
            "units" => self.unit_result_lbl.text().to_string(),
            _ => {
                let e = self.expr.borrow().clone();
                if e.is_empty() {
                    self.last_result.borrow().clone()
                } else {
                    e
                }
            }
        };
        let cb = gtk::Clipboard::get(&gdk::SELECTION_CLIPBOARD);
        cb.set_text(&text);
        self.win.show_toast(&format!("Copied: {text}"), 1800);
    }

    // --- Programmer Mode ---

    fn sync_programmer(&self) {
        let v = self.prog_val.get();
        let u = v as u64;
        self.prog_hex_lbl.set_text(&format!("HEX  {:X}", u));
        self.prog_dec_lbl.set_text(&format!("DEC  {}", v));
        self.prog_oct_lbl.set_text(&format!("OCT  {:o}", u));
        let bin_str = if v == 0 {
            "0".to_string()
        } else {
            let raw = format!("{u:b}");
            // Group into 4-bit nibbles
            let pad = (4 - raw.len() % 4) % 4;
            let padded = format!("{}{}", "0".repeat(pad), raw);
            padded
                .as_bytes()
                .chunks(4)
                .map(|c| std::str::from_utf8(c).unwrap_or(""))
                .collect::<Vec<_>>()
                .join(" ")
        };
        self.prog_bin_lbl.set_text(&format!("BIN  {bin_str}"));

        let main = match self.prog_base.get() {
            16 => format!("0x{u:X}"),
            8 => format!("0o{u:o}"),
            2 => format!("0b{u:b}"),
            _ => format!("{v}"),
        };
        self.prog_main_lbl.set_markup(&format!(
            "<span size='24000' font_family='Ubuntu Mono'>{}</span>",
            glib::markup_escape_text(&main)
        ));

        let base = self.prog_base.get();
        for b in self.prog_hex_btns.borrow().iter() {
            b.set_sensitive(base == 16);
        }
        for b in self.prog_dec_btns.borrow().iter() {
            b.set_sensitive(base >= 10);
        }
        for b in self.prog_oct_btns.borrow().iter() {
            b.set_sensitive(base >= 8);
        }
    }

    fn prog_digit(&self, d: i64) {
        let base = self.prog_base.get() as i64;
        if d >= base {
            return;
        }
        let cur = if self.prog_fresh.get() {
            self.prog_fresh.set(false);
            0
        } else {
            self.prog_val.get()
        };
        let next = cur.wrapping_mul(base).wrapping_add(d);
        self.prog_val.set(next);
        self.sync_programmer();
    }

    fn prog_backspace(&self) {
        let base = self.prog_base.get() as i64;
        self.prog_val.set(self.prog_val.get() / base);
        self.sync_programmer();
    }

    fn prog_clear(&self) {
        self.prog_val.set(0);
        *self.prog_op.borrow_mut() = None;
        self.prog_fresh.set(false);
        self.sync_programmer();
    }

    fn prog_set_op(&self, op: &str) {
        if op == "NOT" {
            self.prog_val.set(!self.prog_val.get());
            self.sync_programmer();
            return;
        }
        if op == "NEG" {
            self.prog_val.set(self.prog_val.get().wrapping_neg());
            self.sync_programmer();
            return;
        }
        if self.prog_op.borrow().is_some() && !self.prog_fresh.get() {
            self.prog_eval();
        }
        *self.prog_op.borrow_mut() = Some((self.prog_val.get(), op.to_string()));
        self.prog_fresh.set(true);
    }

    fn prog_eval(&self) {
        let pending = self.prog_op.borrow_mut().take();
        let Some((lhs, op)) = pending else {
            return;
        };
        let rhs = self.prog_val.get();
        let res = match op.as_str() {
            "+" => lhs.wrapping_add(rhs),
            "-" => lhs.wrapping_sub(rhs),
            "*" => lhs.wrapping_mul(rhs),
            "/" => {
                if rhs == 0 {
                    self.win.show_toast("Division by zero", 2000);
                    lhs
                } else {
                    lhs.wrapping_div(rhs)
                }
            }
            "MOD" => {
                if rhs == 0 {
                    0
                } else {
                    lhs.wrapping_rem(rhs)
                }
            }
            "AND" => lhs & rhs,
            "OR" => lhs | rhs,
            "XOR" => lhs ^ rhs,
            "<<" => lhs.wrapping_shl((rhs.clamp(0, 63)) as u32),
            ">>" => lhs.wrapping_shr((rhs.clamp(0, 63)) as u32),
            _ => rhs,
        };
        self.prog_val.set(res);
        self.prog_fresh.set(true);
        self.sync_programmer();
    }

    // --- Currency Mode ---

    fn update_currency(&self) {
        let amt: f64 = self.cur_amount.text().trim().parse().unwrap_or(0.0);
        let from = self
            .cur_from
            .active_id()
            .map(|s| s.to_string())
            .unwrap_or_else(|| "USD".to_string());
        let to = self
            .cur_to
            .active_id()
            .map(|s| s.to_string())
            .unwrap_or_else(|| "EUR".to_string());
        let rates = self.rates.borrow();
        let r_from = rates.get(&from).copied().unwrap_or(1.0);
        let r_to = rates.get(&to).copied().unwrap_or(1.0);
        let converted = if r_from > 0.0 {
            amt / r_from * r_to
        } else {
            0.0
        };
        self.cur_result_lbl.set_markup(&format!(
            "<span size='24000' font_family='Ubuntu Mono'>{converted:.4} {to}</span>"
        ));
    }

    fn refresh_currency_rates(self: &Rc<Self>) {
        self.cur_status_lbl
            .set_text("Fetching live exchange rates from open.er-api.com…");
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(fetch_live_rates());
        });
        let st_weak = Rc::downgrade(self);
        glib::timeout_add_local(Duration::from_millis(80), move || {
            let Some(st) = st_weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            match rx.try_recv() {
                Ok(Some((map, updated))) => {
                    *st.rates.borrow_mut() = map;
                    st.cur_status_lbl
                        .set_text(&format!("Live rates updated: {updated}"));
                    st.update_currency();
                    glib::ControlFlow::Break
                }
                Ok(None) => {
                    st.cur_status_lbl
                        .set_text("Offline — using built-in reference exchange rates");
                    st.update_currency();
                    glib::ControlFlow::Break
                }
                Err(mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
                Err(mpsc::TryRecvError::Disconnected) => glib::ControlFlow::Break,
            }
        });
    }

    // --- Unit Converter Mode ---

    fn populate_unit_combos(&self, cat: UnitCategory) {
        self.unit_cat.set(cat);
        self.unit_from.remove_all();
        self.unit_to.remove_all();
        for &(id, name, _) in category_units(cat) {
            self.unit_from.append(Some(id), name);
            self.unit_to.append(Some(id), name);
        }
        self.unit_from.set_active(Some(0));
        self.unit_to.set_active(Some(1));
        self.update_units();
    }

    fn update_units(&self) {
        let val: f64 = self.unit_input.text().trim().parse().unwrap_or(0.0);
        let from = self
            .unit_from
            .active_id()
            .map(|s| s.to_string())
            .unwrap_or_default();
        let to = self
            .unit_to
            .active_id()
            .map(|s| s.to_string())
            .unwrap_or_default();
        let out = convert_unit(self.unit_cat.get(), val, &from, &to);
        self.unit_result_lbl.set_markup(&format!(
            "<span size='24000' font_family='Ubuntu Mono'>{} {}</span>",
            glib::markup_escape_text(&format_number(out)),
            glib::markup_escape_text(&to)
        ));
    }
}

fn calc_btn(label: &str, accent: bool) -> gtk::Button {
    let b = gtk::Button::with_label(label);
    b.style_context().add_class("mua-btn");
    if accent {
        b.style_context().add_class("mua-btn-accent");
    }
    b.set_hexpand(true);
    b.set_vexpand(true);
    b.set_size_request(52, 42);
    b
}

fn main() -> glib::ExitCode {
    let app = MuaApplication::new("org.unity78.Calculator");
    app.run_with(|gtk_app| {
        if let Some(existing) = gtk_app.active_window() {
            existing.present();
            return;
        }

        let win = Rc::new(MuaWindow::new(gtk_app, "Calculator", 660, 560, 10.0));
        win.set_icon_name("unity-calculator");

        let stack = gtk::Stack::new();
        stack.set_transition_type(gtk::StackTransitionType::Crossfade);
        stack.set_transition_duration(140);
        win.content_area.pack_start(&stack, true, true, 0);

        // --- Page 1: Standard (+ History sidebar) ---
        let std_root = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        std_root.set_border_width(14);

        let std_left = gtk::Box::new(gtk::Orientation::Vertical, 10);
        let std_disp = MuaGlassCard::new(4);
        let std_expr_lbl = gtk::Label::new(Some(""));
        std_expr_lbl.set_xalign(1.0);
        std_expr_lbl.style_context().add_class("mua-dim");
        let std_val_lbl = gtk::Label::new(None);
        std_val_lbl.set_xalign(1.0);
        std_val_lbl.set_selectable(true);
        std_val_lbl.set_ellipsize(pango::EllipsizeMode::Start);
        std_disp.widget.pack_start(&std_expr_lbl, false, false, 0);
        std_disp.widget.pack_start(&std_val_lbl, false, false, 4);
        std_left.pack_start(&std_disp.widget, false, false, 0);

        let std_grid = gtk::Grid::new();
        std_grid.set_row_spacing(6);
        std_grid.set_column_spacing(6);
        std_grid.set_row_homogeneous(true);
        std_grid.set_column_homogeneous(true);
        let std_layout: &[&[(&str, &str, bool)]] = &[
            &[("C", "C", false), ("⌫", "BS", false), ("%", "%", false), ("÷", "/", false)],
            &[("7", "7", false), ("8", "8", false), ("9", "9", false), ("×", "*", false)],
            &[("4", "4", false), ("5", "5", false), ("6", "6", false), ("−", "-", false)],
            &[("1", "1", false), ("2", "2", false), ("3", "3", false), ("+", "+", false)],
            &[("±", "SIGN", false), ("0", "0", false), (".", ".", false), ("=", "EQ", true)],
        ];
        let mut std_buttons: Vec<(gtk::Button, String)> = Vec::new();
        for (r, row) in std_layout.iter().enumerate() {
            for (c, &(lbl, act, accent)) in row.iter().enumerate() {
                let b = calc_btn(lbl, accent);
                std_grid.attach(&b, c as i32, r as i32, 1, 1);
                std_buttons.push((b, act.to_string()));
            }
        }
        std_left.pack_start(&std_grid, true, true, 0);
        std_root.pack_start(&std_left, true, true, 0);

        let hist_card = MuaGlassCard::new(6);
        hist_card.widget.set_size_request(190, -1);
        let hist_hdr = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        hist_hdr.pack_start(
            &mua_section_header("History", Some("document-open-recent-symbolic")),
            true,
            true,
            0,
        );
        let b_clr_hist = gtk::Button::with_label("Clear");
        b_clr_hist.style_context().add_class("mua-btn");
        hist_hdr.pack_end(&b_clr_hist, false, false, 0);
        hist_card.widget.pack_start(&hist_hdr, false, false, 0);
        let hist_sw = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
        hist_sw.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        let history_box = gtk::Box::new(gtk::Orientation::Vertical, 4);
        hist_sw.add(&history_box);
        hist_card.widget.pack_start(&hist_sw, true, true, 0);
        std_root.pack_start(&hist_card.widget, false, false, 0);
        stack.add_named(&std_root, "standard");

        // --- Page 2: Scientific ---
        let sci_vb = gtk::Box::new(gtk::Orientation::Vertical, 10);
        sci_vb.set_border_width(14);
        let sci_disp = MuaGlassCard::new(4);
        let sci_top = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let deg_btn = gtk::Button::with_label("DEG");
        deg_btn.style_context().add_class("mua-btn");
        let sci_expr_lbl = gtk::Label::new(Some(""));
        sci_expr_lbl.set_xalign(1.0);
        sci_expr_lbl.style_context().add_class("mua-dim");
        sci_top.pack_start(&deg_btn, false, false, 0);
        sci_top.pack_start(&sci_expr_lbl, true, true, 0);
        let sci_val_lbl = gtk::Label::new(None);
        sci_val_lbl.set_xalign(1.0);
        sci_val_lbl.set_selectable(true);
        sci_disp.widget.pack_start(&sci_top, false, false, 0);
        sci_disp.widget.pack_start(&sci_val_lbl, false, false, 4);
        sci_vb.pack_start(&sci_disp.widget, false, false, 0);

        let sci_grid = gtk::Grid::new();
        sci_grid.set_row_spacing(6);
        sci_grid.set_column_spacing(6);
        sci_grid.set_row_homogeneous(true);
        sci_grid.set_column_homogeneous(true);
        let sci_layout: &[&[(&str, &str, bool)]] = &[
            &[("sin", "sin(", false), ("cos", "cos(", false), ("tan", "tan(", false), ("π", "pi", false), ("C", "C", false), ("⌫", "BS", false)],
            &[("asin", "asin(", false), ("acos", "acos(", false), ("atan", "atan(", false), ("e", "e", false), ("(", "(", false), (")", ")", false)],
            &[("ln", "ln(", false), ("log", "log(", false), ("√x", "sqrt(", false), ("7", "7", false), ("8", "8", false), ("9", "9", false)],
            &[("xʸ", "^", false), ("x²", "^2", false), ("n!", "!", false), ("4", "4", false), ("5", "5", false), ("6", "6", false)],
            &[("exp", "exp(", false), ("|x|", "abs(", false), ("÷", "/", false), ("1", "1", false), ("2", "2", false), ("3", "3", false)],
            &[("×", "*", false), ("−", "-", false), ("+", "+", false), ("0", "0", false), (".", ".", false), ("=", "EQ", true)],
        ];
        let mut sci_buttons: Vec<(gtk::Button, String)> = Vec::new();
        for (r, row) in sci_layout.iter().enumerate() {
            for (c, &(lbl, act, accent)) in row.iter().enumerate() {
                let b = calc_btn(lbl, accent);
                sci_grid.attach(&b, c as i32, r as i32, 1, 1);
                sci_buttons.push((b, act.to_string()));
            }
        }
        sci_vb.pack_start(&sci_grid, true, true, 0);
        stack.add_named(&sci_vb, "scientific");

        // --- Page 3: Programmer ---
        let prog_vb = gtk::Box::new(gtk::Orientation::Vertical, 10);
        prog_vb.set_border_width(14);
        let prog_disp = MuaGlassCard::new(4);
        let prog_main_lbl = gtk::Label::new(None);
        prog_main_lbl.set_xalign(1.0);
        prog_main_lbl.set_selectable(true);
        prog_disp.widget.pack_start(&prog_main_lbl, false, false, 2);

        let prog_hex_lbl = gtk::Label::new(Some("HEX  0"));
        let prog_dec_lbl = gtk::Label::new(Some("DEC  0"));
        let prog_oct_lbl = gtk::Label::new(Some("OCT  0"));
        let prog_bin_lbl = gtk::Label::new(Some("BIN  0"));
        for l in [&prog_hex_lbl, &prog_dec_lbl, &prog_oct_lbl, &prog_bin_lbl] {
            l.set_xalign(0.0);
            l.set_selectable(true);
            l.style_context().add_class("mua-dim");
            prog_disp.widget.pack_start(l, false, false, 0);
        }
        prog_vb.pack_start(&prog_disp.widget, false, false, 0);

        let base_row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let mut base_btns = Vec::new();
        for &(name, base) in &[("HEX", 16u32), ("DEC", 10), ("OCT", 8), ("BIN", 2)] {
            let b = gtk::Button::with_label(name);
            b.style_context().add_class("mua-btn");
            base_row.pack_start(&b, true, true, 0);
            base_btns.push((b, base));
        }
        prog_vb.pack_start(&base_row, false, false, 0);

        let prog_grid = gtk::Grid::new();
        prog_grid.set_row_spacing(6);
        prog_grid.set_column_spacing(6);
        prog_grid.set_row_homogeneous(true);
        prog_grid.set_column_homogeneous(true);
        let prog_layout: &[&[(&str, &str, bool)]] = &[
            &[("AND", "AND", false), ("OR", "OR", false), ("XOR", "XOR", false), ("NOT", "NOT", false), ("<<", "<<", false), (">>", ">>", false)],
            &[("A", "D10", false), ("B", "D11", false), ("7", "D7", false), ("8", "D8", false), ("9", "D9", false), ("C", "CLR", false)],
            &[("C", "D12", false), ("D", "D13", false), ("4", "D4", false), ("5", "D5", false), ("6", "D6", false), ("⌫", "BS", false)],
            &[("E", "D14", false), ("F", "D15", false), ("1", "D1", false), ("2", "D2", false), ("3", "D3", false), ("+", "+", false)],
            &[("MOD", "MOD", false), ("±", "NEG", false), ("0", "D0", false), ("−", "-", false), ("×", "*", false), ("=", "EQ", true)],
        ];
        let mut prog_buttons: Vec<(gtk::Button, String)> = Vec::new();
        let mut prog_hex_btns = Vec::new();
        let mut prog_dec_btns = Vec::new();
        let mut prog_oct_btns = Vec::new();
        for (r, row) in prog_layout.iter().enumerate() {
            for (c, &(lbl, act, accent)) in row.iter().enumerate() {
                let b = calc_btn(lbl, accent);
                if let Some(d_str) = act.strip_prefix('D') {
                    if let Ok(d) = d_str.parse::<u32>() {
                        if d >= 10 {
                            prog_hex_btns.push(b.clone());
                        } else if d >= 8 {
                            prog_dec_btns.push(b.clone());
                        } else if d >= 2 {
                            prog_oct_btns.push(b.clone());
                        }
                    }
                }
                prog_grid.attach(&b, c as i32, r as i32, 1, 1);
                prog_buttons.push((b, act.to_string()));
            }
        }
        prog_vb.pack_start(&prog_grid, true, true, 0);
        stack.add_named(&prog_vb, "programmer");

        // --- Page 4: Currency Converter ---
        let cur_vb = gtk::Box::new(gtk::Orientation::Vertical, 12);
        cur_vb.set_border_width(18);
        let cur_card = MuaGlassCard::new(10);
        let cur_hdr = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        cur_hdr.pack_start(
            &mua_section_header("Live Currency Converter", Some("accessories-calculator-symbolic")),
            true,
            true,
            0,
        );
        let b_refresh_rates = gtk::Button::with_label("Refresh Rates");
        b_refresh_rates.style_context().add_class("mua-btn");
        cur_hdr.pack_end(&b_refresh_rates, false, false, 0);
        cur_card.widget.pack_start(&cur_hdr, false, false, 0);

        let cur_amount = gtk::Entry::new();
        cur_amount.set_text("100");
        cur_amount.set_placeholder_text(Some("Amount"));
        cur_card.widget.pack_start(&cur_amount, false, false, 0);

        let cur_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let cur_from = gtk::ComboBoxText::new();
        let cur_to = gtk::ComboBoxText::new();
        for &(code, name, _) in CURRENCIES {
            cur_from.append(Some(code), &format!("{code} — {name}"));
            cur_to.append(Some(code), &format!("{code} — {name}"));
        }
        cur_from.set_active_id(Some("USD"));
        cur_to.set_active_id(Some("EUR"));
        let b_cur_swap = gtk::Button::with_label("⇄");
        b_cur_swap.style_context().add_class("mua-btn");
        cur_row.pack_start(&cur_from, true, true, 0);
        cur_row.pack_start(&b_cur_swap, false, false, 0);
        cur_row.pack_start(&cur_to, true, true, 0);
        cur_card.widget.pack_start(&cur_row, false, false, 0);

        let cur_result_lbl = gtk::Label::new(None);
        cur_result_lbl.set_xalign(0.0);
        cur_result_lbl.set_selectable(true);
        cur_card.widget.pack_start(&cur_result_lbl, false, false, 8);

        let cur_status_lbl = gtk::Label::new(Some("Loading live rates…"));
        cur_status_lbl.set_xalign(0.0);
        cur_status_lbl.style_context().add_class("mua-dim");
        cur_card.widget.pack_start(&cur_status_lbl, false, false, 0);

        cur_vb.pack_start(&cur_card.widget, false, false, 0);
        stack.add_named(&cur_vb, "currency");

        // --- Page 5: Unit Converter ---
        let unit_vb = gtk::Box::new(gtk::Orientation::Vertical, 12);
        unit_vb.set_border_width(18);
        let unit_card = MuaGlassCard::new(10);
        unit_card.widget.pack_start(
            &mua_section_header("Unit Converter", Some("preferences-system-symbolic")),
            false,
            false,
            0,
        );

        let cat_row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let mut cat_btns = Vec::new();
        for &(lbl, cat) in &[
            ("Length", UnitCategory::Length),
            ("Weight", UnitCategory::Weight),
            ("Temperature", UnitCategory::Temperature),
            ("Data", UnitCategory::Data),
        ] {
            let b = gtk::Button::with_label(lbl);
            b.style_context().add_class("mua-btn");
            cat_row.pack_start(&b, true, true, 0);
            cat_btns.push((b, cat));
        }
        unit_card.widget.pack_start(&cat_row, false, false, 0);

        let unit_input = gtk::Entry::new();
        unit_input.set_text("1");
        unit_input.set_placeholder_text(Some("Enter value"));
        unit_card.widget.pack_start(&unit_input, false, false, 0);

        let u_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let unit_from = gtk::ComboBoxText::new();
        let unit_to = gtk::ComboBoxText::new();
        let b_u_swap = gtk::Button::with_label("⇄");
        b_u_swap.style_context().add_class("mua-btn");
        u_row.pack_start(&unit_from, true, true, 0);
        u_row.pack_start(&b_u_swap, false, false, 0);
        u_row.pack_start(&unit_to, true, true, 0);
        unit_card.widget.pack_start(&u_row, false, false, 0);

        let unit_result_lbl = gtk::Label::new(None);
        unit_result_lbl.set_xalign(0.0);
        unit_result_lbl.set_selectable(true);
        unit_card.widget.pack_start(&unit_result_lbl, false, false, 8);
        unit_vb.pack_start(&unit_card.widget, false, false, 0);
        stack.add_named(&unit_vb, "units");

        // Bottom Lens Bar
        let active_mode = RefCell::new("standard".to_string());
        let st_stack = stack.clone();
        let mode_ref: Rc<RefCell<String>> = Rc::new(RefCell::new("standard".to_string()));
        let mode_ref_cb = mode_ref.clone();
        let lens_bar = MuaLensBar::new(
            &[
                ("standard", "Standard", "accessories-calculator-symbolic"),
                ("scientific", "Scientific", "applications-science-symbolic"),
                ("programmer", "Programmer", "utilities-terminal-symbolic"),
                ("currency", "Currency", "emblem-default-symbolic"),
                ("units", "Units", "preferences-system-symbolic"),
            ],
            move |lid| {
                st_stack.set_visible_child_name(lid);
                *mode_ref_cb.borrow_mut() = lid.to_string();
            },
        );
        win.set_lens_bar(&lens_bar);
        let _ = active_mode;

        let state = Rc::new(CalcState {
            win: win.clone(),
            stack: stack.clone(),
            lens_bar: lens_bar.clone(),
            active_mode: RefCell::new("standard".to_string()),
            expr: RefCell::new(String::new()),
            last_result: RefCell::new("0".to_string()),
            just_evaluated: Cell::new(false),
            use_deg: Cell::new(true),
            history: RefCell::new(Vec::new()),
            std_expr_lbl,
            std_val_lbl,
            sci_expr_lbl,
            sci_val_lbl,
            deg_btn: deg_btn.clone(),
            history_box,
            prog_val: Cell::new(0),
            prog_base: Cell::new(10),
            prog_op: RefCell::new(None),
            prog_fresh: Cell::new(false),
            prog_hex_lbl,
            prog_dec_lbl,
            prog_oct_lbl,
            prog_bin_lbl,
            prog_main_lbl,
            prog_hex_btns: RefCell::new(prog_hex_btns),
            prog_dec_btns: RefCell::new(prog_dec_btns),
            prog_oct_btns: RefCell::new(prog_oct_btns),
            rates: RefCell::new(fallback_rates()),
            cur_amount: cur_amount.clone(),
            cur_from: cur_from.clone(),
            cur_to: cur_to.clone(),
            cur_result_lbl,
            cur_status_lbl,
            unit_cat: Cell::new(UnitCategory::Length),
            unit_input: unit_input.clone(),
            unit_from: unit_from.clone(),
            unit_to: unit_to.clone(),
            unit_result_lbl,
        });

        // Wire Standard & Scientific buttons
        for (b, act) in std_buttons.into_iter().chain(sci_buttons.into_iter()) {
            let st = state.clone();
            b.connect_clicked(move |_| match act.as_str() {
                "C" => st.clear_all(),
                "BS" => st.backspace(),
                "SIGN" => st.toggle_sign(),
                "EQ" => st.evaluate(),
                tok => st.append_token(tok),
            });
        }

        {
            let st = state.clone();
            deg_btn.connect_clicked(move |b| {
                let next = !st.use_deg.get();
                st.use_deg.set(next);
                b.set_label(if next { "DEG" } else { "RAD" });
                st.sync_displays();
            });
        }
        {
            let st = state.clone();
            b_clr_hist.connect_clicked(move |_| {
                st.history.borrow_mut().clear();
                st.rebuild_history();
            });
        }

        // Wire Programmer mode
        for (b, base) in base_btns {
            let st = state.clone();
            b.connect_clicked(move |_| {
                st.prog_base.set(base);
                st.sync_programmer();
            });
        }
        for (b, act) in prog_buttons {
            let st = state.clone();
            b.connect_clicked(move |_| {
                if let Some(d_str) = act.strip_prefix('D') {
                    if let Ok(d) = d_str.parse::<i64>() {
                        st.prog_digit(d);
                    }
                } else {
                    match act.as_str() {
                        "CLR" => st.prog_clear(),
                        "BS" => st.prog_backspace(),
                        "EQ" => st.prog_eval(),
                        op => st.prog_set_op(op),
                    }
                }
            });
        }

        // Wire Currency mode
        {
            let st = state.clone();
            cur_amount.connect_changed(move |_| st.update_currency());
        }
        {
            let st = state.clone();
            cur_from.connect_changed(move |_| st.update_currency());
        }
        {
            let st = state.clone();
            cur_to.connect_changed(move |_| st.update_currency());
        }
        {
            let st = state.clone();
            b_cur_swap.connect_clicked(move |_| {
                let a = st.cur_from.active_id();
                let b = st.cur_to.active_id();
                if let (Some(fa), Some(tb)) = (a, b) {
                    st.cur_from.set_active_id(Some(&tb));
                    st.cur_to.set_active_id(Some(&fa));
                    st.update_currency();
                }
            });
        }
        {
            let st = state.clone();
            b_refresh_rates.connect_clicked(move |_| st.refresh_currency_rates());
        }

        // Wire Unit Converter
        for (b, cat) in cat_btns {
            let st = state.clone();
            b.connect_clicked(move |_| st.populate_unit_combos(cat));
        }
        {
            let st = state.clone();
            unit_input.connect_changed(move |_| st.update_units());
        }
        {
            let st = state.clone();
            unit_from.connect_changed(move |_| st.update_units());
        }
        {
            let st = state.clone();
            unit_to.connect_changed(move |_| st.update_units());
        }
        {
            let st = state.clone();
            b_u_swap.connect_clicked(move |_| {
                let a = st.unit_from.active_id();
                let b = st.unit_to.active_id();
                if let (Some(fa), Some(tb)) = (a, b) {
                    st.unit_from.set_active_id(Some(&tb));
                    st.unit_to.set_active_id(Some(&fa));
                    st.update_units();
                }
            });
        }

        // Full Keyboard Input
        {
            let st = state.clone();
            let mr = mode_ref.clone();
            win.window.connect_key_press_event(move |_, ev| {
                if ev
                    .state()
                    .intersects(gdk::ModifierType::CONTROL_MASK | gdk::ModifierType::MOD1_MASK)
                {
                    return glib::Propagation::Proceed;
                }
                let mode = mr.borrow().clone();
                *st.active_mode.borrow_mut() = mode.clone();
                if mode == "currency" || mode == "units" {
                    return glib::Propagation::Proceed;
                }
                let kv = ev.keyval();
                if mode == "programmer" {
                    if kv == gdk::keys::constants::Return || kv == gdk::keys::constants::KP_Enter {
                        st.prog_eval();
                        return glib::Propagation::Stop;
                    }
                    if kv == gdk::keys::constants::BackSpace {
                        st.prog_backspace();
                        return glib::Propagation::Stop;
                    }
                    if kv == gdk::keys::constants::Escape || kv == gdk::keys::constants::Delete {
                        st.prog_clear();
                        return glib::Propagation::Stop;
                    }
                    if let Some(ch) = kv.to_unicode() {
                        if let Some(d) = ch.to_digit(16) {
                            st.prog_digit(d as i64);
                            return glib::Propagation::Stop;
                        }
                        match ch {
                            '+' => { st.prog_set_op("+"); return glib::Propagation::Stop; }
                            '-' => { st.prog_set_op("-"); return glib::Propagation::Stop; }
                            '*' => { st.prog_set_op("*"); return glib::Propagation::Stop; }
                            '/' => { st.prog_set_op("/"); return glib::Propagation::Stop; }
                            '&' => { st.prog_set_op("AND"); return glib::Propagation::Stop; }
                            '|' => { st.prog_set_op("OR"); return glib::Propagation::Stop; }
                            '^' => { st.prog_set_op("XOR"); return glib::Propagation::Stop; }
                            '~' => { st.prog_set_op("NOT"); return glib::Propagation::Stop; }
                            '=' => { st.prog_eval(); return glib::Propagation::Stop; }
                            _ => {}
                        }
                    }
                    return glib::Propagation::Proceed;
                }

                // Standard & Scientific keyboard handling
                if kv == gdk::keys::constants::Return || kv == gdk::keys::constants::KP_Enter {
                    st.evaluate();
                    return glib::Propagation::Stop;
                }
                if kv == gdk::keys::constants::BackSpace {
                    st.backspace();
                    return glib::Propagation::Stop;
                }
                if kv == gdk::keys::constants::Escape || kv == gdk::keys::constants::Delete {
                    st.clear_all();
                    return glib::Propagation::Stop;
                }
                if let Some(ch) = kv.to_unicode() {
                    if ch == '=' {
                        st.evaluate();
                        return glib::Propagation::Stop;
                    }
                    if ch.is_ascii_digit()
                        || matches!(ch, '.' | '+' | '-' | '*' | '/' | '%' | '^' | '(' | ')' | '!')
                    {
                        st.append_token(&ch.to_string());
                        return glib::Propagation::Stop;
                    }
                }
                glib::Propagation::Proceed
            });
        }

        // Global Menu & Alt HUD
        {
            let st_cp = state.clone();
            let mr_cp = mode_ref.clone();
            let st_cl = state.clone();
            let st_ch = state.clone();
            let w_q = win.window.clone();
            win.add_menu(
                gtk_app,
                "_Calculator",
                vec![
                    MuaMenuItem::action("_Copy Result", "copy", Some("<Control>c"), move || {
                        *st_cp.active_mode.borrow_mut() = mr_cp.borrow().clone();
                        st_cp.copy_result();
                    }),
                    MuaMenuItem::action("C_lear", "clear", Some("<Control>l"), move || {
                        st_cl.clear_all();
                        st_cl.prog_clear();
                    }),
                    MuaMenuItem::action("Clear _History", "clear-history", None, move || {
                        st_ch.history.borrow_mut().clear();
                        st_ch.rebuild_history();
                    }),
                    MuaMenuItem::Separator,
                    MuaMenuItem::action("_Quit", "quit", Some("<Control>q"), move || w_q.close()),
                ],
            );

            let lb1 = lens_bar.clone();
            let lb2 = lens_bar.clone();
            let lb3 = lens_bar.clone();
            let lb4 = lens_bar.clone();
            let lb5 = lens_bar.clone();
            win.add_menu(
                gtk_app,
                "_Mode",
                vec![
                    MuaMenuItem::action("_Standard", "mode-std", Some("<Control>1"), move || lb1.select("standard")),
                    MuaMenuItem::action("S_cientific", "mode-sci", Some("<Control>2"), move || lb2.select("scientific")),
                    MuaMenuItem::action("_Programmer", "mode-prog", Some("<Control>3"), move || lb3.select("programmer")),
                    MuaMenuItem::action("C_urrency", "mode-cur", Some("<Control>4"), move || lb4.select("currency")),
                    MuaMenuItem::action("_Unit Converter", "mode-unit", Some("<Control>5"), move || lb5.select("units")),
                ],
            );

            let w_ab = win.clone();
            win.add_menu(
                gtk_app,
                "_Help",
                vec![MuaMenuItem::action("_About Calculator", "about", None, move || {
                    show_mua_dialog(
                        &w_ab.window,
                        &w_ab.chameleon,
                        "Calculator 7.8.1 (Rust MUA)",
                        "Standard, Scientific, Programmer, Live Internet Currency Converter & Unit Converter with Chameleon glass.",
                    );
                })],
            );
        }

        // Initial state
        lens_bar.select("standard");
        state.sync_displays();
        state.rebuild_history();
        state.sync_programmer();
        state.populate_unit_combos(UnitCategory::Length);
        state.update_currency();
        state.refresh_currency_rates();

        let _ = (&state.stack, &state.lens_bar, &state.deg_btn);
        win.show_all();
    })
}
