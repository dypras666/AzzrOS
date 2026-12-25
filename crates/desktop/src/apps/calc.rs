// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

use crate::{app::*, gfx::*, lang::{decimal, lang, thousands}};

/// `expr` and `result` are kept without thousands marks: those are only added when drawing.
pub struct Calc { expr: String, result: Option<String>, rupiah: bool, hover: Option<usize>, w: i32, h: i32 }
impl Default for Calc { fn default() -> Self { Calc { expr: String::new(), result: None, rupiah: lang() == 0, hover: None, w: 264, h: 334 } } }

const KEYS: [&str; 20] = ["C", "(", ")", "÷", "7", "8", "9", "×", "4", "5", "6", "−", "1", "2", "3", "+", "0", ",", "⌫", "="];
/// The switch for amounts in rupiah, numbered after the keys.
const RP: usize = KEYS.len();

impl Calc {
    fn cell(&self, i: usize) -> Rect {
        if i == RP { return rect(12, 11, 38, 24) }
        let (cw, ch) = ((self.w - 50) / 4, (self.h - 140) / 5);
        rect(10 + (i as i32 % 4) * (cw + 10), 96 + (i as i32 / 4) * (ch + 8), cw, ch)
    }
    fn hit(&self, x: i32, y: i32) -> Option<usize> { (0..=RP).find(|i| self.cell(*i).contains(x, y)) }
    /// The large line, and the sum above it once there is a result.
    fn lines(&self) -> (String, Option<String>) {
        let expr = if self.expr.is_empty() { "0".into() } else if self.rupiah { group(&self.expr) } else { self.expr.clone() };
        match &self.result {
            Some(r) => (eval(r).filter(|_| self.rupiah).map_or(r.clone(), rupiah), Some(expr)),
            None => (expr, None),
        }
    }
    fn press(&mut self, k: &str) {
        // After "=", a digit starts afresh and an operator carries on from the result.
        if let Some(r) = self.result.take() { self.expr = if "÷×−+".contains(k) && eval(&r).is_some() { r } else { String::new() } }
        match k {
            "C" => self.expr.clear(),
            "⌫" => { self.expr.pop(); }
            "=" => if !self.expr.is_empty() { self.result = Some(eval(&self.expr).map_or(tr("Tidak valid").into(), format)) },
            "," => if self.expr.len() < 60 { self.expr.push(decimal()) },
            k => if self.expr.len() < 60 { self.expr.push_str(k) },
        }
    }
}

impl App for Calc {
    fn title(&self) -> String { tr("Kalkulator").into() }
    fn draw(&mut self, c: &mut Canvas) {
        let t = theme();
        c.fill(c.bounds(), t.panel);
        let (big, sum) = self.lines();
        if let Some(s) = sum { let w = text_width(Face::Ui, 14.0, &s).min(c.w - 76); c.text_in(rect(c.w - 16 - w, 14, w, 20), Face::Ui, 14.0, t.dim, &s) }
        let r = self.cell(RP);
        let key = if t.dark { 0xff3f4148 } else { 0xffffffff };
        c.rrect(r, 7, if self.rupiah { t.accent } else { key });
        if self.hover == Some(RP) { c.rrect(r, 7, if self.rupiah { 0x20ffffff } else { t.hover }) }
        c.text_center(r, Face::Ui, 13.0, if self.rupiah { 0xffffffff } else { t.dim }, "Rp");
        let mut size = 36.0;
        while size > 15.0 && text_width(Face::Ui, size, &big) > c.w - 32 { size -= 1.0 }
        let w = text_width(Face::Ui, size, &big).min(c.w - 24);
        c.text_in(rect(c.w - 16 - w, 36, w, 48), Face::Ui, size, t.text, &big);
        for (i, k) in KEYS.iter().enumerate() {
            let r = self.cell(i);
            let op = i % 4 == 3;
            let bg = if op { t.accent } else { key };
            c.rrect(r, 10, bg);
            if self.hover == Some(i) { c.rrect(r, 10, if op { 0x20ffffff } else { t.hover }) }
            let fg = if op { 0xffffffff } else { t.text };
            let mut dot = [0; 4];
            if *k == "⌫" {
                let (x, y) = (r.x as f32 + r.w as f32 / 2.0, r.y as f32 + r.h as f32 / 2.0);
                c.line(x - 8.0, y, x + 8.0, y, 2.0, fg); c.line(x - 8.0, y, x - 3.0, y - 5.0, 2.0, fg); c.line(x - 8.0, y, x - 3.0, y + 5.0, 2.0, fg);
            } else { c.text_center(r, Face::Ui, 18.0, fg, if *k == "," { decimal().encode_utf8(&mut dot) } else { k }) }
        }
    }
    fn event(&mut self, e: Event, _cx: &mut Cx) -> bool {
        match e {
            Event::Down { x, y, .. } => match self.hit(x, y) { Some(RP) => { self.rupiah = !self.rupiah; true } Some(i) => { self.press(KEYS[i]); true } None => false },
            Event::Move { x, y, .. } => { let n = self.hit(x, y); let ch = n != self.hover; self.hover = n; ch }
            Event::Leave => self.hover.take().is_some(),
            Event::Key { key, mods } if !mods.cmd && !mods.ctrl => {
                match key {
                    Key::Enter => self.press("="), Key::Backspace => self.press("⌫"), Key::Esc | Key::Delete => self.press("C"),
                    // The marks between thousands appear by themselves, so typing one adds nothing.
                    Key::Char(ch) if self.rupiah && ch == thousands() => return false,
                    Key::Char(ch) => match ch {
                        '*' => self.press("×"), '/' => self.press("÷"), '-' => self.press("−"), '.' | ',' => self.press(","), '=' => self.press("="),
                        '0'..='9' | '+' | '(' | ')' => self.press(ch.encode_utf8(&mut [0; 4])), _ => return false,
                    },
                    _ => return false,
                }
                true
            }
            _ => false,
        }
    }
    fn resized(&mut self, w: i32, h: i32) { self.w = w; self.h = h }
}

pub fn format(v: f64) -> String {
    let s = if v != 0.0 && (v.abs() >= 1e15 || v.abs() < 1e-9) { format!("{v:e}") } else {
        let s = format!("{v:.10}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    };
    if s == "-0" { "0".into() } else { s.replace('.', decimal().encode_utf8(&mut [0; 4])) }
}

/// Put a mark between the thousands of every number in `s`, which has none yet.
fn group(s: &str) -> String {
    let c: Vec<char> = s.chars().collect();
    let (mut out, mut whole) = (String::new(), true);
    for (i, ch) in c.iter().enumerate() {
        if !ch.is_ascii_digit() { whole = !matches!(ch, ',' | '.' | 'e') }
        else if whole && i > 0 && c[i - 1].is_ascii_digit() && c[i..].iter().take_while(|c| c.is_ascii_digit()).count() % 3 == 0 { out.push(thousands()) }
        out.push(*ch);
    }
    out
}

/// An amount of money: Rp1.500.000, or Rp3.333,33 when there are cents.
fn rupiah(v: f64) -> String {
    let n = v.abs();
    // Less than half a cent is not nothing: show it in full.
    let s = if n > 0.0 && n < 0.005 { format(n) } else { let s = format!("{n:.2}"); s.strip_suffix(".00").unwrap_or(&s).replace('.', decimal().encode_utf8(&mut [0; 4])) };
    format!("{}Rp{}", if v < 0.0 { "-" } else { "" }, group(&s))
}

/// Evaluate + - * / and brackets; both `,` and `.` are decimal marks.
pub fn eval(s: &str) -> Option<f64> {
    let t: Vec<char> = s.chars().filter(|c| !c.is_whitespace()).map(|c| match c { '×' => '*', '÷' => '/', '−' => '-', ',' => '.', c => c }).collect();
    let mut i = 0;
    let v = sum(&t, &mut i, 0)?;
    (i == t.len() && v.is_finite()).then_some(v)
}
fn sum(t: &[char], i: &mut usize, depth: u32) -> Option<f64> {
    let mut v = product(t, i, depth)?;
    while let Some(c @ ('+' | '-')) = t.get(*i).copied() { *i += 1; let r = product(t, i, depth)?; if c == '+' { v += r } else { v -= r } }
    Some(v)
}
fn product(t: &[char], i: &mut usize, depth: u32) -> Option<f64> {
    let mut v = atom(t, i, depth)?;
    while let Some(c @ ('*' | '/')) = t.get(*i).copied() { *i += 1; let r = atom(t, i, depth)?; if c == '*' { v *= r } else { v /= r } }
    Some(v)
}
fn atom(t: &[char], i: &mut usize, depth: u32) -> Option<f64> {
    if depth > 100 { return None }
    match t.get(*i)? {
        '-' => { *i += 1; atom(t, i, depth + 1).map(|v| -v) }
        '(' => { *i += 1; let v = sum(t, i, depth + 1)?; (t.get(*i) == Some(&')')).then(|| *i += 1)?; Some(v) }
        _ => { let s = *i; while t.get(*i).is_some_and(|c| c.is_ascii_digit() || *c == '.') { *i += 1 } t[s..*i].iter().collect::<String>().parse().ok() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn arithmetic() {
        for (e, v) in [("1+2*3", 7.0), ("(1+2)×3", 9.0), ("10/4", 2.5), ("-3--4", 1.0), ("0,1+0,2", 0.1 + 0.2), ("8-3-2", 3.0)] { assert_eq!(eval(e), Some(v), "{e}") }
        for e in ["", "1+", "(1", "1/0", "2)", "1..2"] { assert_eq!(eval(e), None, "{e}") }
        assert_eq!(format(0.1 + 0.2), "0,3");
        assert_eq!(format(100.0), "100");
        assert!(eval(&"(".repeat(5000)).is_none());
    }
    #[test] fn thousands_are_marked() {
        for (a, b) in [("999", "999"), ("1000", "1.000"), ("1500000×2+12345,67891", "1.500.000×2+12.345,67891"), ("(100000", "(100.000"), ("1,5e20", "1,5e20")] { assert_eq!(group(a), b) }
        for (v, s) in [(0.0, "Rp0"), (1.5e6, "Rp1.500.000"), (1e4 / 3.0, "Rp3.333,33"), (2500.5, "Rp2.500,50"), (-75000.0, "-Rp75.000"), (999.999, "Rp1.000"), (0.001, "Rp0,001")] { assert_eq!(rupiah(v), s) }
        crate::lang::set_lang(1);
        assert_eq!(rupiah(1234567.5), "Rp1,234,567.50");
        crate::lang::set_lang(0);
    }
    #[test] fn a_sum_in_rupiah() {
        let (mut text, mut st) = (String::new(), Settings::default());
        let mut c = Calc::default();
        let mut keys = |c: &mut Calc, s: &str| for ch in s.chars() {
            let key = if ch == '=' { Key::Enter } else { Key::Char(ch) };
            c.event(Event::Key { key, mods: Mods::default() }, &mut Cx { actions: vec![], clipboard: &mut text, settings: &mut st });
        };
        keys(&mut c, "1.500.000*2");
        assert_eq!(c.lines(), ("1.500.000×2".into(), None));
        keys(&mut c, "=");
        assert_eq!(c.lines(), ("Rp3.000.000".into(), Some("1.500.000×2".into())));
        // Carrying on uses the whole result, not the cents that are shown.
        keys(&mut c, "C10000/3=");
        assert_eq!(c.lines().0, "Rp3.333,33");
        keys(&mut c, "*3=");
        assert_eq!(c.lines().0, "Rp10.000");
        keys(&mut c, "1/0=");
        assert_eq!(c.lines().0, "Tidak valid");
        c.rupiah = false;
        keys(&mut c, "1500000+0.5=");
        assert_eq!(c.lines(), ("1500000,5".into(), Some("1500000+0,5".into())));
    }
}
