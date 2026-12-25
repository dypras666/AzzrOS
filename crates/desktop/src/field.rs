// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! A one-line text field, and a check box.
use crate::{app::*, gfx::*};

#[derive(Default, Clone)]
pub struct Field { pub text: String, pub secret: bool }

impl Field {
    pub fn secret() -> Self { Field { text: String::new(), secret: true } }
    /// Returns true when the text changed.
    pub fn key(&mut self, key: Key, mods: Mods) -> bool {
        match key {
            Key::Backspace if mods.cmd || mods.ctrl => { self.text.clear(); true }
            Key::Backspace => self.text.pop().is_some(),
            Key::Char(c) if !mods.cmd && !mods.ctrl && self.text.len() < 200 => { self.text.push(c); true }
            _ => false,
        }
    }
    pub fn draw(&self, c: &mut Canvas, r: Rect, focused: bool) {
        let t = theme();
        c.rrect(r, 6, t.field);
        if focused { c.rrect_outline(r, 6, 2.0, t.accent) } else { c.rrect_outline(r, 6, 1.0, t.line) }
        let s = if self.secret { "•".repeat(self.text.chars().count()) } else { self.text.clone() };
        let old = c.push_clip(r.inset(3));
        // The end stays in sight, for that is where typing happens.
        let x = r.x + 10 - (text_width(Face::Ui, 14.0, &s) - (r.w - 24)).max(0);
        let w = c.text(x, r.y + (r.h - line_height(Face::Ui, 14.0)) / 2, Face::Ui, 14.0, t.text, &s);
        if focused { c.fill(rect(x + w + 1, r.y + 8, 1, r.h - 16), t.accent) }
        c.set_clip(old);
    }
}

/// A box to tick, with its label to the right on one or two lines.
pub fn check_box(c: &mut Canvas, r: Rect, on: bool, label: &str) {
    let t = theme();
    let b = rect(r.x, r.y + 1, 18, 18);
    c.rrect(b, 5, if on { t.accent } else { t.field });
    if on {
        let (x, y) = (b.x as f32, b.y as f32);
        c.line(x + 4.5, y + 9.5, x + 7.8, y + 12.8, 2.0, 0xffffffff);
        c.line(x + 7.8, y + 12.8, x + 13.5, y + 5.8, 2.0, 0xffffffff);
    } else { c.rrect_outline(b, 5, 1.0, t.dim) }
    let (one, two) = two_lines(Face::Ui, 13.0, label, r.w - 28);
    c.text_in(rect(r.x + 28, r.y, r.w - 28, 20), Face::Ui, 13.0, t.text, &one);
    if !two.is_empty() { c.text_in(rect(r.x + 28, r.y + 18, r.w - 28, 20), Face::Ui, 13.0, t.text, &two) }
}
