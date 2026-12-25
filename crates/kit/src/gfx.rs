// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! Software canvas. Pixels are premultiplied ARGB; colours passed in are straight ARGB.
use std::cell::RefCell;
use std::collections::HashMap;

pub type Color = u32;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Rect { pub x: i32, pub y: i32, pub w: i32, pub h: i32 }

pub const fn rect(x: i32, y: i32, w: i32, h: i32) -> Rect { Rect { x, y, w, h } }

// Programs say where they have drawn, so any number can end up here: the sums stop at the largest one.
impl Rect {
    pub fn right(&self) -> i32 { self.x.saturating_add(self.w) }
    pub fn bottom(&self) -> i32 { self.y.saturating_add(self.h) }
    pub fn is_empty(&self) -> bool { self.w <= 0 || self.h <= 0 }
    pub fn contains(&self, x: i32, y: i32) -> bool { x >= self.x && y >= self.y && x < self.right() && y < self.bottom() }
    pub fn inset(&self, d: i32) -> Rect { let both = d.saturating_mul(2); rect(self.x.saturating_add(d), self.y.saturating_add(d), self.w.saturating_sub(both), self.h.saturating_sub(both)) }
    pub fn offset(&self, dx: i32, dy: i32) -> Rect { rect(self.x.saturating_add(dx), self.y.saturating_add(dy), self.w, self.h) }
    pub fn intersect(&self, o: &Rect) -> Rect {
        let (x, y) = (self.x.max(o.x), self.y.max(o.y));
        rect(x, y, self.right().min(o.right()).saturating_sub(x).max(0), self.bottom().min(o.bottom()).saturating_sub(y).max(0))
    }
    pub fn union(&self, o: &Rect) -> Rect {
        if self.is_empty() { return *o }
        if o.is_empty() { return *self }
        let (x, y) = (self.x.min(o.x), self.y.min(o.y));
        rect(x, y, self.right().max(o.right()).saturating_sub(x), self.bottom().max(o.bottom()).saturating_sub(y))
    }
}

pub fn with_alpha(c: Color, a: u32) -> Color { (c & 0xff_ffff) | (a.min(255) << 24) }

pub fn mix(a: Color, b: Color, t: f32) -> Color {
    let t = (t.clamp(0.0, 1.0) * 256.0) as u32;
    let mut out = 0;
    for s in [0, 8, 16, 24] {
        out |= ((((a >> s) & 255) * (256 - t) + ((b >> s) & 255) * t) >> 8) << s;
    }
    out
}

/// Premultiply a straight colour, scaled by a 0..=255 coverage.
#[inline(always)]
fn premul(c: Color, cov: u32) -> u32 {
    let a = ((c >> 24) * cov + 127) / 255;
    if a == 255 { return c }
    let rb = ((c & 0xff00ff) * a + 0x800080) >> 8 & 0xff00ff;
    let g = ((c & 0xff00) * a + 0x8000) >> 8 & 0xff00;
    a << 24 | rb | g
}

/// src-over with premultiplied source.
#[inline(always)]
fn over(dst: u32, src: u32) -> u32 {
    let ia = 256 - (src >> 24) - (src >> 31);
    let rb = ((dst & 0xff00ff) * ia >> 8) & 0xff00ff;
    let ag = ((dst >> 8 & 0xff00ff) * ia) & 0xff00ff00;
    src.wrapping_add(rb | ag)
}

#[inline(always)]
fn scale_px(p: u32, a: u32) -> u32 {
    let rb = ((p & 0xff00ff) * a >> 8) & 0xff00ff;
    let ag = ((p >> 8 & 0xff00ff) * a) & 0xff00ff00;
    rb | ag
}

pub struct Canvas { pub w: i32, pub h: i32, pub px: Vec<u32>, clip: Rect }

impl Canvas {
    pub fn new(w: i32, h: i32) -> Self {
        let (w, h) = (w.max(1), h.max(1));
        Canvas { w, h, px: vec![0; (w * h) as usize], clip: rect(0, 0, w, h) }
    }
    pub fn bounds(&self) -> Rect { rect(0, 0, self.w, self.h) }
    pub fn clip(&self) -> Rect { self.clip }
    /// Replace the clip, returning the old one.
    pub fn set_clip(&mut self, r: Rect) -> Rect { std::mem::replace(&mut self.clip, r.intersect(&rect(0, 0, self.w, self.h))) }
    /// Narrow the clip, returning the old one.
    pub fn push_clip(&mut self, r: Rect) -> Rect { let c = self.clip.intersect(&r); self.set_clip(c) }

    fn row(&mut self, y: i32, x0: i32, x1: i32) -> &mut [u32] {
        let b = (y * self.w) as usize;
        &mut self.px[b + x0 as usize..b + x1 as usize]
    }

    pub fn fill(&mut self, r: Rect, c: Color) {
        let r = r.intersect(&self.clip);
        if r.is_empty() { return }
        let s = premul(c, 255);
        for y in r.y..r.bottom() {
            let row = self.row(y, r.x, r.right());
            if s >> 24 == 255 { row.fill(s) } else { for p in row { *p = over(*p, s) } }
        }
    }

    /// Fill a signed-distance shape with antialiasing. `paint` gets the pixel's y as 0..1 in `b`.
    pub fn sdf(&mut self, b: Rect, dist: impl Fn(f32, f32) -> f32, paint: impl Fn(f32) -> Color) {
        let r = b.intersect(&self.clip);
        if r.is_empty() { return }
        for y in r.y..r.bottom() {
            let c = paint((y - b.y) as f32 / b.h.max(1) as f32);
            let row = self.row(y, r.x, r.right());
            for (i, p) in row.iter_mut().enumerate() {
                let d = dist((r.x + i as i32) as f32 + 0.5, y as f32 + 0.5);
                if d < 0.5 {
                    let cov = ((0.5 - d).min(1.0) * 255.0) as u32;
                    *p = over(*p, premul(c, cov));
                }
            }
        }
    }

    pub fn rrect(&mut self, r: Rect, rad: i32, c: Color) { self.rrect_grad(r, rad, c, c) }

    pub fn rrect_grad(&mut self, r: Rect, rad: i32, top: Color, bot: Color) {
        let v = r.intersect(&self.clip);
        if v.is_empty() { return }
        let rad = rad.min(r.w / 2).min(r.h / 2).max(0);
        for y in v.y..v.bottom() {
            let c = if top == bot { top } else { mix(top, bot, (y - r.y) as f32 / r.h as f32) };
            let s = premul(c, 255);
            let corner = y < r.y + rad || y >= r.bottom() - rad;
            for (i, p) in self.row(y, v.x, v.right()).iter_mut().enumerate() {
                let x = v.x + i as i32;
                if corner && (x < r.x + rad || x >= r.right() - rad) {
                    let cov = corner_cov(r, rad, x, y);
                    if cov > 0 { *p = over(*p, premul(c, cov)) }
                } else {
                    *p = over(*p, s);
                }
            }
        }
    }

    pub fn rrect_outline(&mut self, r: Rect, rad: i32, width: f32, c: Color) {
        let (cx, cy) = (r.x as f32 + r.w as f32 / 2.0, r.y as f32 + r.h as f32 / 2.0);
        let (hw, hh, rad) = (r.w as f32 / 2.0, r.h as f32 / 2.0, rad as f32);
        let t = width.ceil() as i32 + 1;
        let mid = rect(r.x + t.max(rad as i32), r.y + t, r.w - 2 * t.max(rad as i32), r.h - 2 * t);
        // Four bands, so that the empty middle of a large box costs nothing.
        for b in [rect(r.x, r.y, r.w, t.max(rad as i32)), rect(r.x, r.bottom() - t.max(rad as i32), r.w, t.max(rad as i32)),
                  rect(r.x, r.y + t.max(rad as i32), t, r.h - 2 * t.max(rad as i32)), rect(r.right() - t, r.y + t.max(rad as i32), t, r.h - 2 * t.max(rad as i32))] {
            if b.is_empty() || (mid.w > 0 && mid.intersect(&b) == b) { continue }
            self.sdf(b, |x, y| { let d = sd_rrect(x - cx, y - cy, hw, hh, rad); d.max(-d - width) }, |_| c);
        }
    }

    pub fn circle(&mut self, cx: f32, cy: f32, r: f32, c: Color) {
        let b = rect((cx - r) as i32 - 1, (cy - r) as i32 - 1, (2.0 * r) as i32 + 3, (2.0 * r) as i32 + 3);
        self.sdf(b, |x, y| (x - cx).hypot(y - cy) - r, |_| c);
    }

    pub fn line(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, width: f32, c: Color) {
        let m = width as i32 + 2;
        let b = rect(x0.min(x1) as i32 - m, y0.min(y1) as i32 - m, (x0 - x1).abs() as i32 + 2 * m + 1, (y0 - y1).abs() as i32 + 2 * m + 1);
        let (dx, dy) = (x1 - x0, y1 - y0);
        let len2 = (dx * dx + dy * dy).max(1e-6);
        self.sdf(b, |x, y| {
            let t = (((x - x0) * dx + (y - y0) * dy) / len2).clamp(0.0, 1.0);
            (x - x0 - dx * t).hypot(y - y0 - dy * t) - width / 2.0
        }, |_| c);
    }

    /// Soft drop shadow around `r`; the inside of `r` is left alone.
    pub fn shadow(&mut self, r: Rect, rad: i32, blur: i32, dy: i32, alpha: u32) {
        let s = r.offset(0, dy);
        let area = rect(s.x - blur, s.y - blur, s.w + 2 * blur, s.h + 2 * blur).intersect(&self.clip);
        if area.is_empty() { return }
        let (cx, cy) = (s.x as f32 + s.w as f32 / 2.0, s.y as f32 + s.h as f32 / 2.0);
        let (hw, hh) = (s.w as f32 / 2.0, s.h as f32 / 2.0);
        let (inner, sides) = (r.inset(rad.max(1)), r.inset(1));
        for y in area.y..area.bottom() {
            let covered = y >= inner.y && y < inner.bottom();
            for (x, p) in (area.x..area.right()).zip(self.row(y, area.x, area.right())) {
                if covered && x >= sides.x && x < sides.right() { continue }
                let d = sd_rrect(x as f32 + 0.5 - cx, y as f32 + 0.5 - cy, hw, hh, rad as f32);
                let t = (1.0 - (d + blur as f32 * 0.25) / (blur as f32 * 1.25)).clamp(0.0, 1.0);
                let a = (t * t * alpha as f32) as u32;
                if a > 0 { *p = over(*p, a << 24) }
            }
        }
    }

    /// Copy an opaque surface with rounded corners.
    pub fn blit_rounded(&mut self, src: &Canvas, dx: i32, dy: i32, rad: i32) {
        let r = rect(dx, dy, src.w, src.h);
        let v = r.intersect(&self.clip);
        if v.is_empty() { return }
        for y in v.y..v.bottom() {
            let so = ((y - dy) * src.w) as usize;
            let s = &src.px[so + (v.x - dx) as usize..so + (v.right() - dx) as usize];
            let d = self.row(y, v.x, v.right());
            if rad > 0 && (y < r.y + rad || y >= r.bottom() - rad) {
                for (i, (d, s)) in d.iter_mut().zip(s).enumerate() {
                    let x = v.x + i as i32;
                    let cov = if x < r.x + rad || x >= r.right() - rad { corner_cov(r, rad, x, y) } else { 255 };
                    if cov > 0 { *d = over(*d, premul(*s | 0xff00_0000, cov)) }
                }
            } else {
                d.copy_from_slice(s);
            }
        }
    }

    /// Alpha-blend a premultiplied surface.
    pub fn blit(&mut self, src: &Canvas, dx: i32, dy: i32) {
        let v = rect(dx, dy, src.w, src.h).intersect(&self.clip);
        if v.is_empty() { return }
        for y in v.y..v.bottom() {
            let so = ((y - dy) * src.w) as usize;
            let s = &src.px[so + (v.x - dx) as usize..so + (v.right() - dx) as usize];
            for (d, s) in self.row(y, v.x, v.right()).iter_mut().zip(s) {
                if *s >> 24 != 0 { *d = over(*d, *s) }
            }
        }
    }

    /// Bilinear scaled blend into `to`, with a global alpha of 0..=256.
    pub fn blit_scaled(&mut self, src: &Canvas, to: Rect, alpha: u32) {
        let v = to.intersect(&self.clip);
        if v.is_empty() { return }
        let (sx, sy) = ((src.w << 16) / to.w, (src.h << 16) / to.h);
        // The two neighbours in the source, and how much of the second one: for a column this is the same in every row.
        let from = |i: i32, step: i32, n: i32| {
            let f = (i * step + step / 2 - 32768).max(0);
            let a = (f >> 16).min(n - 1);
            (a as usize, (a + 1).min(n - 1) as usize, (f >> 8 & 255) as u32)
        };
        let columns: Vec<_> = (v.x..v.right()).map(|x| from(x - to.x, sx, src.w)).collect();
        let line = |y: usize| &src.px[y * src.w as usize..][..src.w as usize];
        for y in v.y..v.bottom() {
            let (y0, y1, ty) = from(y - to.y, sy, src.h);
            let (top, low) = (line(y0), line(y1));
            for (p, &(x0, x1, tx)) in self.row(y, v.x, v.right()).iter_mut().zip(&columns) {
                let a = scale_px(top[x0], 256 - tx) + scale_px(top[x1], tx);
                let b = scale_px(low[x0], 256 - tx) + scale_px(low[x1], tx);
                *p = over(*p, scale_px(scale_px(a, 256 - ty) + scale_px(b, ty), alpha));
            }
        }
    }

    /// Frosted glass: blur what is already drawn under `r`, tint it, clip it to a rounded box.
    pub fn glass(&mut self, r: Rect, rad: i32, tint: Color) {
        const Q: i32 = 4;
        let v = r.intersect(&self.bounds());
        if v.is_empty() || v.intersect(&self.clip).is_empty() { return }
        let (sw, sh) = ((v.w + Q - 1) / Q, (v.h + Q - 1) / Q);
        let mut small = Canvas::new(sw, sh);
        for y in 0..sh {
            for x in 0..sw {
                let (mut rs, mut gs, mut bs, mut n) = (0, 0, 0, 0);
                for yy in (0..Q).step_by(2) {
                    for xx in (0..Q).step_by(2) {
                        let (px, py) = (v.x + x * Q + xx, v.y + y * Q + yy);
                        if px < v.right() && py < v.bottom() {
                            let p = self.px[(py * self.w + px) as usize];
                            rs += p >> 16 & 255; gs += p >> 8 & 255; bs += p & 255; n += 1;
                        }
                    }
                }
                small.px[(y * sw + x) as usize] = 0xff00_0000 | (rs / n) << 16 | (gs / n) << 8 | bs / n;
            }
        }
        for _ in 0..2 { box_blur(&mut small, 4) }
        let mut full = Canvas::new(v.w, v.h);
        full.blit_scaled(&small, rect(0, 0, sw * Q, sh * Q), 256);
        full.fill(full.bounds(), tint);
        // Corners are computed against `r`, which may stick out of the screen.
        if v == r { self.blit_rounded(&full, v.x, v.y, rad) } else { self.blit_rounded(&full, v.x, v.y, 0) }
    }

    /// Draw text with its baseline box starting at `y`; returns the advance width.
    pub fn text(&mut self, x: i32, y: i32, font: Face, size: f32, c: Color, s: &str) -> i32 { self.text_slanted(x, y, font, size, c, s, 0.0) }

    /// The same, leaning to the right: 0.2 looks like italics.
    #[allow(clippy::too_many_arguments)]
    pub fn text_slanted(&mut self, x: i32, y: i32, font: Face, size: f32, c: Color, s: &str, slant: f32) -> i32 {
        let clip = self.clip;
        FONTS.with(|f| {
            let mut f = f.borrow_mut();
            let base = y + f.ascent(font, size);
            let mut pen = x as f32;
            let (mut prev, mut letter) = (None, 0.0);
            for ch in s.chars() {
                pen += f.kern(font, size, prev, ch);
                prev = Some(ch);
                let g = f.glyph(font, size, ch);
                let (gx, gy) = ((pen + sign_shift(ch, letter, size)).round() as i32 + g.x, base + g.y);
                pen += g.adv;
                if g.adv > 0.0 { letter = g.adv }
                if slant != 0.0 {
                    // Each row moves by a fraction of a pixel, shared between two neighbours.
                    for yy in gy.max(clip.y)..(gy + g.h).min(clip.bottom()) {
                        let shift = (base - yy) as f32 * slant;
                        let (whole, part) = (shift.floor(), ((shift - shift.floor()) * 256.0) as u32);
                        let row = &g.cov[((yy - gy) * g.w) as usize..((yy - gy + 1) * g.w) as usize];
                        for i in 0..=g.w {
                            let xx = gx + i + whole as i32;
                            if xx < clip.x || xx >= clip.right() { continue }
                            let at = |i: i32| if i >= 0 && i < g.w { row[i as usize] as u32 } else { 0 };
                            let cov = (at(i) * (256 - part) + at(i - 1) * part) >> 8;
                            let p = &mut self.px[(yy * self.w + xx) as usize];
                            if cov > 0 { *p = over(*p, premul(c, cov)) }
                        }
                    }
                    continue;
                }
                let v = rect(gx, gy, g.w, g.h).intersect(&clip);
                if v.is_empty() { continue }
                for yy in v.y..v.bottom() {
                    let so = ((yy - gy) * g.w) as usize;
                    let row = &g.cov[so + (v.x - gx) as usize..so + (v.right() - gx) as usize];
                    let d = (yy * self.w) as usize;
                    for (p, cov) in self.px[d + v.x as usize..d + v.right() as usize].iter_mut().zip(row) {
                        if *cov > 0 { *p = over(*p, premul(c, *cov as u32)) }
                    }
                }
            }
            (pen - x as f32).ceil() as i32
        })
    }

    pub fn text_center(&mut self, r: Rect, font: Face, size: f32, c: Color, s: &str) {
        let w = text_width(font, size, s);
        self.text(r.x + (r.w - w) / 2, r.y + (r.h - line_height(font, size)) / 2, font, size, c, s);
    }

    /// Left-aligned, vertically centred, shortened with an ellipsis if it does not fit.
    pub fn text_in(&mut self, r: Rect, font: Face, size: f32, c: Color, s: &str) {
        let y = r.y + (r.h - line_height(font, size)) / 2;
        self.text(r.x, y, font, size, c, &ellipsize(font, size, s, r.w));
    }
}

/// Whether the interface fonts can show a character.
pub fn has_glyph(c: char) -> bool { FONTS.with(|f| f.borrow().faces[..2].iter().all(|f| f.lookup_glyph_index(c) != 0)) }

/// Break into two lines at a space if it does not fit on one.
pub fn two_lines(font: Face, size: f32, s: &str, max: i32) -> (String, String) {
    if text_width(font, size, s) <= max { return (s.into(), String::new()) }
    let at = s.char_indices().filter(|(i, c)| *c == ' ' && text_width(font, size, &s[..*i]) <= max).last().map(|(i, _)| i);
    match at { Some(i) => (s[..i].into(), s[i + 1..].into()), None => (s.into(), String::new()) }
}

pub fn ellipsize(font: Face, size: f32, s: &str, max: i32) -> String {
    if text_width(font, size, s) <= max { return s.to_string() }
    let mut t: Vec<char> = s.chars().collect();
    while !t.is_empty() {
        t.pop();
        let cand: String = t.iter().collect::<String>() + "…";
        if text_width(font, size, &cand) <= max { return cand }
    }
    String::new()
}

fn box_blur(c: &mut Canvas, r: i32) {
    let (w, h) = (c.w, c.h);
    let mut tmp = vec![0u32; c.px.len()];
    let pass = |src: &[u32], dst: &mut [u32], n: i32, m: i32, step: usize, stride: usize| {
        for j in 0..m as usize {
            let at = |i: i32| src[j * stride + i.clamp(0, n - 1) as usize * step];
            let (mut a, mut g, mut b) = (0u32, 0u32, 0u32);
            for i in -r..=r { let p = at(i); a += p >> 16 & 255; g += p >> 8 & 255; b += p & 255; }
            let d = (2 * r + 1) as u32;
            for i in 0..n {
                dst[j * stride + i as usize * step] = 0xff00_0000 | (a / d) << 16 | (g / d) << 8 | b / d;
                let (o, p) = (at(i - r), at(i + r + 1));
                a = a + (p >> 16 & 255) - (o >> 16 & 255);
                g = g + (p >> 8 & 255) - (o >> 8 & 255);
                b = b + (p & 255) - (o & 255);
            }
        }
    };
    pass(&c.px, &mut tmp, w, h, 1, w as usize);
    pass(&tmp, &mut c.px, h, w, w as usize, 1);
}

pub fn sd_rrect(x: f32, y: f32, hw: f32, hh: f32, r: f32) -> f32 {
    let (qx, qy) = (x.abs() - hw + r, y.abs() - hh + r);
    qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r
}

fn corner_cov(r: Rect, rad: i32, x: i32, y: i32) -> u32 {
    let d = sd_rrect(x as f32 + 0.5 - r.x as f32 - r.w as f32 / 2.0, y as f32 + 0.5 - r.y as f32 - r.h as f32 / 2.0,
                     r.w as f32 / 2.0, r.h as f32 / 2.0, rad as f32);
    ((0.5 - d).clamp(0.0, 1.0) * 255.0) as u32
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Face { Ui = 0, Bold = 1, Mono = 2 }

/// The Lampung script is not in Unicode yet; the Azzura Lampung font has it on these private code points.
fn is_lampung(ch: char) -> bool { matches!(ch, '\u{ef80}'..='\u{efa4}') }
/// Its letters are lower than Latin ones, so they are drawn this much larger.
const LAMPUNG_SCALE: f32 = 1.25;

/// How far to move a Lampung sign so that it sits on the letter before it, which is `adv` wide.
/// The font draws signs 0.33 em left of the pen. A vowel goes left of the middle and a final
/// consonant right of it, so that both fit; signs below the letter go in the middle.
fn sign_shift(ch: char, adv: f32, size: f32) -> f32 {
    let side = match ch {
        '\u{ef94}' | '\u{ef96}' | '\u{ef98}' => -0.125,
        '\u{ef9b}'..='\u{ef9d}' => 0.125,
        '\u{ef95}' | '\u{ef97}' | '\u{ef9a}' => 0.0,
        _ => return 0.0,
    };
    (0.33 + side) * size * LAMPUNG_SCALE - adv / 2.0
}

struct Glyph { x: i32, y: i32, w: i32, h: i32, adv: f32, cov: Vec<u8> }

struct Fonts { faces: [fontdue::Font; 4], cache: HashMap<(Face, u32, char), Glyph> }

thread_local!(static FONTS: RefCell<Fonts> = RefCell::new(Fonts::load()));

impl Fonts {
    fn load() -> Self {
        let f = |b: &[u8]| fontdue::Font::from_bytes(b, fontdue::FontSettings::default()).expect("built-in font");
        Fonts {
            faces: [f(include_bytes!("../assets/Inter-Regular.ttf")), f(include_bytes!("../assets/Inter-SemiBold.ttf")),
                    f(include_bytes!("../assets/JetBrainsMono-Regular.ttf")), f(include_bytes!("../assets/AzzuraLampung-Regular.ttf"))],
            cache: HashMap::new(),
        }
    }
    fn ascent(&self, f: Face, s: f32) -> i32 { self.faces[f as usize].horizontal_line_metrics(s).map_or(s, |m| m.ascent).round() as i32 }
    fn kern(&self, f: Face, s: f32, prev: Option<char>, ch: char) -> f32 {
        if is_lampung(ch) { return 0.0 }
        prev.and_then(|p| self.faces[f as usize].horizontal_kern(p, ch, s)).unwrap_or(0.0)
    }
    fn glyph(&mut self, f: Face, s: f32, ch: char) -> &Glyph {
        // A runaway file full of odd characters must not grow the cache for ever.
        if self.cache.len() > 4096 { self.cache.clear() }
        let faces = &self.faces;
        self.cache.entry((f, s.to_bits(), ch)).or_insert_with(|| {
            let (m, cov) = if is_lampung(ch) { faces[3].rasterize(ch, s * LAMPUNG_SCALE) } else { faces[f as usize].rasterize(ch, s) };
            Glyph { x: m.xmin, y: -m.ymin - m.height as i32, w: m.width as i32, h: m.height as i32, adv: m.advance_width, cov }
        })
    }
}

pub fn text_width(font: Face, size: f32, s: &str) -> i32 {
    FONTS.with(|f| {
        let mut f = f.borrow_mut();
        let (mut w, mut prev) = (0.0, None);
        for ch in s.chars() { w += f.kern(font, size, prev, ch) + f.glyph(font, size, ch).adv; prev = Some(ch); }
        w.ceil() as i32
    })
}

pub fn char_advance(font: Face, size: f32) -> f32 { FONTS.with(|f| f.borrow_mut().glyph(font, size, 'M').adv) }

pub fn line_height(font: Face, size: f32) -> i32 {
    FONTS.with(|f| f.borrow().faces[font as usize].horizontal_line_metrics(size).map_or(size * 1.2, |m| m.ascent - m.descent).round() as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A program can claim to have drawn anywhere. That must neither stop the desktop nor reach outside its picture.
    #[test]
    fn rectangles_take_any_numbers() {
        let screen = rect(0, 0, 640, 480);
        let odd = [i32::MIN, i32::MIN + 1, -641, -1, 0, 1, 479, 640, i32::MAX - 1, i32::MAX];
        for x in odd { for y in odd { for w in odd { for h in odd {
            let r = rect(x, y, w, h);
            let i = r.intersect(&screen);
            assert!(i.is_empty() || i.x >= 0 && i.y >= 0 && i.right() <= 640 && i.bottom() <= 480, "{r:?} gave {i:?}");
            assert_eq!(i.is_empty(), screen.intersect(&r).is_empty(), "{r:?}");
            (r.contains(x, y), r.union(&screen), r.inset(x), r.offset(w, h));
        } } } }
        assert!(rect(i32::MAX, 0, 100, 100).intersect(&screen).is_empty());
        assert_eq!(rect(-10, 470, 30, 30).intersect(&screen), rect(0, 470, 20, 10));
        assert_eq!(rect(600, 0, i32::MAX, i32::MAX).intersect(&screen), rect(600, 0, 40, 480));
    }

    #[test]
    fn lampung_signs_sit_on_their_letter() {
        FONTS.with(|f| {
            let mut f = f.borrow_mut();
            for ch in '\u{ef80}'..='\u{efa4}' { assert_ne!(f.faces[3].lookup_glyph_index(ch), 0, "the font lacks {ch:?}") }
            let size = 40.0;
            for letter in '\u{ef80}'..='\u{ef93}' {
                let adv = f.glyph(Face::Ui, size, letter).adv;
                let mut middle = |ch| { let g = f.glyph(Face::Ui, size, ch); assert_eq!(g.adv, 0.0); adv + sign_shift(ch, adv, size) + g.x as f32 + g.w as f32 / 2.0 };
                let (vowel, below, last) = (middle('\u{ef94}'), middle('\u{ef95}'), middle('\u{ef9c}'));
                assert!(0.0 < vowel && vowel < below && below < last && last < adv, "{letter:?}: {vowel} {below} {last} of {adv}");
                assert!((below - adv / 2.0).abs() < 1.5, "{letter:?}: {below} of {adv}");
            }
        })
    }
}
