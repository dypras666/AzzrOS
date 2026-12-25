use crate::{app::*, gfx::*, lang::decimal};

pub struct Calc { expr: String, result: Option<String>, hover: Option<usize>, w: i32, h: i32 }
impl Default for Calc { fn default() -> Self { Calc { expr: String::new(), result: None, hover: None, w: 264, h: 334 } } }

const KEYS: [&str; 20] = ["C", "(", ")", "÷", "7", "8", "9", "×", "4", "5", "6", "−", "1", "2", "3", "+", "0", ",", "⌫", "="];

impl Calc {
    fn cell(&self, i: usize) -> Rect {
        let (cw, ch) = ((self.w - 50) / 4, (self.h - 140) / 5);
        rect(10 + (i as i32 % 4) * (cw + 10), 96 + (i as i32 / 4) * (ch + 8), cw, ch)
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
        let big = self.result.as_deref().unwrap_or(if self.expr.is_empty() { "0" } else { &self.expr });
        if self.result.is_some() { let w = text_width(Face::Ui, 14.0, &self.expr).min(c.w - 30); c.text_in(rect(c.w - 16 - w, 14, w, 20), Face::Ui, 14.0, t.dim, &self.expr) }
        let mut size = 36.0;
        while size > 15.0 && text_width(Face::Ui, size, big) > c.w - 32 { size -= 1.0 }
        let w = text_width(Face::Ui, size, big).min(c.w - 24);
        c.text_in(rect(c.w - 16 - w, 36, w, 48), Face::Ui, size, t.text, big);
        for (i, k) in KEYS.iter().enumerate() {
            let r = self.cell(i);
            let op = i % 4 == 3;
            let bg = if op { t.accent } else if t.dark { 0xff3f4148 } else { 0xffffffff };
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
            Event::Down { x, y, .. } => match (0..20).find(|i| self.cell(*i).contains(x, y)) { Some(i) => { self.press(KEYS[i]); true } None => false },
            Event::Move { x, y, .. } => { let n = (0..20).find(|i| self.cell(*i).contains(x, y)); let ch = n != self.hover; self.hover = n; ch }
            Event::Leave => self.hover.take().is_some(),
            Event::Key { key, mods } if !mods.cmd && !mods.ctrl => {
                match key {
                    Key::Enter => self.press("="), Key::Backspace => self.press("⌫"), Key::Esc | Key::Delete => self.press("C"),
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
}
