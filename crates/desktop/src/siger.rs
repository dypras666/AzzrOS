// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! The siger, the golden crown of Lampung, wherever the desktop shows it: as the mark of the system, worn by dialogs, and
//! as a measure of progress, for its points can light up group by group from the middle outwards.
use crate::{app::theme, gfx::*};
use brand::{BOTTOM, GROUPS, TOP};
use std::{cell::RefCell, collections::HashMap, rc::Rc};

/// How many groups of points there are to light.
pub const STEPS: usize = GROUPS.len();

/// Width, groups that shine, and either the background that the others sink into or the one colour of it all.
type Which = (i32, usize, Option<Color>, Color);
thread_local!(static CACHE: RefCell<HashMap<Which, Rc<Canvas>>> = RefCell::default());

pub fn height(width: i32) -> i32 { (width as f32 * (BOTTOM - TOP) / 2.0).ceil() as i32 }

fn picture(which: Which) -> Rc<Canvas> {
    CACHE.with_borrow_mut(|all| {
        if all.len() > 60 { all.clear() }
        all.entry(which).or_insert_with(|| {
            let (width, lit, one, ground) = which;
            let mut c = Canvas::new(width + 2, height(width) + 2);
            let lit = match lit { 0 => 0.0, n => GROUPS[n.min(STEPS) - 1] };
            let px = brand::siger(c.w, c.h, c.w as f32 / 2.0, c.h as f32 / 2.0, width as f32, lit, |c| mix(ground, c, 0.28));
            for (i, (col, a)) in px.into_iter().enumerate().filter(|p| p.1 .1 > 0) { let (x, y) = (i as i32 % c.w, i as i32 / c.w); c.fill(rect(x, y, 1, 1), with_alpha(one.unwrap_or(col), a as u32 * (one.unwrap_or(!0) >> 24) / 255)) }
            Rc::new(c)
        }).clone()
    })
}

/// In gold, `width` wide, with its middle at `x` and its lower edge at `bottom`. `lit` groups of points shine.
pub fn gold(c: &mut Canvas, x: i32, bottom: i32, width: i32, lit: usize) {
    let p = picture((width, lit.min(STEPS), None, if lit >= STEPS { 0 } else { theme().bg }));
    c.blit(&p, x - p.w / 2, bottom - p.h + 1);
}

/// In one colour, around a point.
pub fn plain(c: &mut Canvas, x: i32, y: i32, width: i32, col: Color) {
    let p = picture((width, STEPS, Some(col), 0));
    c.blit(&p, x - p.w / 2, y - p.h / 2);
}

/// For work of unknown length: how many groups shine after this many milliseconds.
pub fn turning(ms: u128) -> usize { (ms / 220) as usize % (STEPS + 1) }

/// The width of the siger on a dialog, and how far its band covers the dialog's upper edge.
const WORN: i32 = 128;
const BAND: i32 = 20;
/// Where text can begin in a dialog, below the siger.
pub const HEAD: i32 = BAND + 14;
/// How far the siger stands out above a dialog.
pub const ABOVE: i32 = 60;

/// The panel of a dialog, wearing a siger.
pub fn dialog(c: &mut Canvas, r: Rect) {
    let t = theme();
    c.shadow(r, 14, 42, 10, 110);
    // Gold shows along the upper edge, thinner towards the corners, and joins the siger on both sides.
    c.rrect(r, 14, brand::BRASS);
    let inner = rect(r.x, r.y + 2, r.w, r.h - 2);
    c.rrect(inner, 14, t.panel);
    let old = c.push_clip(rect(r.x, r.y + 14, r.w, r.h));
    c.rrect_outline(inner, 14, 1.0, t.line);
    c.set_clip(old);
    gold(c, r.x + r.w / 2, r.y + BAND, WORN, STEPS);
}

/// A line from side to side with a small siger in the middle.
pub fn rule(c: &mut Canvas, x: i32, y: i32, w: i32) {
    let (t, gap) = (theme(), 26);
    c.fill(rect(x, y, w / 2 - gap, 1), t.line);
    c.fill(rect(x + w / 2 + gap, y, w - w / 2 - gap, 1), t.line);
    gold(c, x + w / 2, y + 9, 30, STEPS);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn a_dialog_stays_in_its_area() {
        let (mut c, r) = (Canvas::new(600, 400), rect(110, 120, 380, 180));
        dialog(&mut c, r);
        assert!(height(WORN) - BAND <= ABOVE, "the siger is higher than it says");
        for y in 0..r.y - ABOVE - 42 { for x in 0..c.w { assert_eq!(c.px[(y * c.w + x) as usize], 0, "{x},{y}") } }
        // It is in the middle.
        let gold = |x: i32| { let p = c.px[((r.y - 10) * c.w + x) as usize]; (p >> 16 & 255) as i32 - (p & 255) as i32 > 60 };
        let (a, b) = ((0..c.w).find(|x| gold(*x)).unwrap(), (0..c.w).rfind(|x| gold(*x)).unwrap());
        assert!((a + b - 2 * r.x - r.w).abs() <= 2 && b - a > 90, "{a} to {b}");
    }
    #[test] fn more_shines_with_each_step() {
        let bright = |n| { let mut c = Canvas::new(200, 100); gold(&mut c, 100, 90, 120, n); c.px.iter().filter(|p| **p >> 16 & 255 > 0x60 && **p & 255 < 0x90 && (**p >> 16 & 255) - (**p & 255) > 0x60).count() };
        for n in 0..STEPS { assert!(bright(n) < bright(n + 1), "{n}") }
        let mut seen: Vec<_> = (0..12).map(|i| turning(i * 220)).collect(); seen.dedup();
        assert_eq!(seen[..6], [0, 1, 2, 3, 4, 0]);
    }
}
