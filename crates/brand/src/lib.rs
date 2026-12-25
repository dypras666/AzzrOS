// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! The SigerOS mark and name, and the start-up picture made of them.
//!
//! The boot program and the desktop both draw from here, so the picture does not change when one takes over from the other.
//! The mark is a siger, the golden crown that brides wear in Lampung. This one has the nine points of the Pepadun people.
#![no_std]
extern crate alloc;

use alloc::{vec, vec::Vec};

pub type Point = (f32, f32);

/// A part of a stroke: put the pen down, or draw to a point in a line or a Bézier curve.
#[derive(Clone, Copy, Debug)]
pub enum Pen { At(f32, f32), To(f32, f32), Curve(Point, Point, Point) }
use Pen::{At, Curve, To};

/// Strokes with round ends.
pub struct Drawing { pub pen: &'static [Pen], pub width: f32 }

/// The right half of the siger's outline, from the top of the middle point down to the middle of the lower edge; the left
/// half is its mirror image. It is 2 wide, from x = -1 to 1, and goes from y = TOP to y = BOTTOM.
/// Nine points: the flame in the middle with one on each shoulder, and three horns on each side.
const HALF: [Pen; 18] = [
    At(0.0, -0.62), Curve((0.02, -0.53), (0.125, -0.49), (0.125, -0.385)), Curve((0.125, -0.33), (0.10, -0.31), (0.10, -0.27)),
    Curve((0.155, -0.255), (0.205, -0.30), (0.215, -0.40)), Curve((0.275, -0.34), (0.315, -0.26), (0.28, -0.175)),
    Curve((0.255, -0.115), (0.18, -0.09), (0.18, -0.02)), Curve((0.18, 0.03), (0.21, 0.05), (0.245, 0.05)),
    Curve((0.315, 0.05), (0.345, -0.08), (0.345, -0.235)), Curve((0.41, -0.175), (0.445, -0.09), (0.44, 0.0)),
    Curve((0.437, 0.055), (0.465, 0.085), (0.51, 0.085)), Curve((0.59, 0.085), (0.625, -0.04), (0.62, -0.195)),
    Curve((0.69, -0.12), (0.72, 0.0), (0.70, 0.12)), Curve((0.69, 0.185), (0.715, 0.225), (0.76, 0.225)),
    Curve((0.845, 0.225), (0.875, 0.08), (0.85, -0.09)), Curve((0.955, 0.0), (1.008, 0.14), (0.985, 0.27)),
    Curve((0.96, 0.42), (0.87, 0.52), (0.73, 0.545)), Curve((0.50, 0.585), (0.25, 0.60), (0.0, 0.60)), To(0.0, 0.60),
];
/// What is engraved in it: the arch above the band.
const ARCH: [Pen; 4] = [At(0.0, 0.055), Curve((0.25, 0.055), (0.52, 0.165), (0.80, 0.40)), To(0.775, 0.425), Curve((0.50, 0.21), (0.25, 0.105), (0.0, 0.105))];
/// Its flowers, each of six petals around a pearl: where they are and how large.
const FLOWERS: [(f32, f32, f32); 3] = [(0.0, 0.34, 0.135), (0.36, 0.385, 0.085), (-0.36, 0.385, 0.085)];
/// For where nine points would run together, below about 40 pixels: five, thicker, without engraving.
const SMALL: [Pen; 10] = [
    At(0.0, -0.66), Curve((0.03, -0.50), (0.19, -0.42), (0.19, -0.24)), Curve((0.19, -0.13), (0.13, -0.10), (0.13, -0.01)),
    Curve((0.13, 0.05), (0.18, 0.08), (0.24, 0.08)), Curve((0.38, 0.08), (0.43, -0.10), (0.41, -0.32)),
    Curve((0.56, -0.20), (0.61, -0.02), (0.55, 0.14)), Curve((0.55, 0.19), (0.59, 0.22), (0.65, 0.22)),
    Curve((0.79, 0.22), (0.85, 0.05), (0.80, -0.16)), Curve((0.95, -0.04), (1.03, 0.16), (0.96, 0.34)), Curve((0.88, 0.54), (0.50, 0.60), (0.0, 0.60)),
];
pub const TOP: f32 = -0.62;
pub const BOTTOM: f32 = 0.60;
/// How far from the middle each group of points reaches: the flame and its shoulders, then each pair of horns.
pub const GROUPS: [f32; 4] = [0.245, 0.51, 0.76, 1.0];

/// "SigerOS". Capitals go from y = -0.5 to 0.5, and the name is as far to the left of 0 as to the right.
pub const NAME: Drawing = Drawing { width: 0.15, pen: &[
    At(-2.04, -0.34), Curve((-2.12, -0.46), (-2.22, -0.50), (-2.33, -0.50)), Curve((-2.53, -0.50), (-2.63, -0.38), (-2.63, -0.25)),
    Curve((-2.63, 0.12), (-2.01, -0.12), (-2.01, 0.24)), Curve((-2.01, 0.40), (-2.13, 0.50), (-2.33, 0.50)), Curve((-2.47, 0.50), (-2.59, 0.45), (-2.66, 0.32)),
    At(-1.71, -0.16), To(-1.71, 0.50), At(-1.71, -0.43), To(-1.71, -0.42),
    At(-1.42, 0.17), Curve((-1.42, -0.01), (-1.29, -0.16), (-1.13, -0.16)), Curve((-0.97, -0.16), (-0.84, -0.01), (-0.84, 0.17)),
    Curve((-0.84, 0.35), (-0.97, 0.50), (-1.13, 0.50)), Curve((-1.29, 0.50), (-1.42, 0.35), (-1.42, 0.17)),
    At(-0.84, -0.16), To(-0.84, 0.52), Curve((-0.84, 0.74), (-0.98, 0.84), (-1.14, 0.84)), Curve((-1.26, 0.84), (-1.34, 0.79), (-1.39, 0.72)),
    At(-0.55, 0.17), To(0.03, 0.17), Curve((0.03, -0.03), (-0.09, -0.16), (-0.26, -0.16)), Curve((-0.42, -0.16), (-0.55, -0.01), (-0.55, 0.17)),
    Curve((-0.55, 0.36), (-0.42, 0.50), (-0.25, 0.50)), Curve((-0.14, 0.50), (-0.06, 0.46), (0.00, 0.38)),
    At(0.31, -0.16), To(0.31, 0.50), At(0.31, 0.16), Curve((0.31, -0.06), (0.45, -0.17), (0.63, -0.16)),
    At(0.83, 0.00), Curve((0.83, -0.28), (1.03, -0.50), (1.27, -0.50)), Curve((1.51, -0.50), (1.71, -0.28), (1.71, 0.00)),
    Curve((1.71, 0.28), (1.51, 0.50), (1.27, 0.50)), Curve((1.03, 0.50), (0.83, 0.28), (0.83, 0.00)),
    At(2.63, -0.34), Curve((2.55, -0.46), (2.45, -0.50), (2.34, -0.50)), Curve((2.14, -0.50), (2.04, -0.38), (2.04, -0.25)),
    Curve((2.04, 0.12), (2.66, -0.12), (2.66, 0.24)), Curve((2.66, 0.40), (2.54, 0.50), (2.34, 0.50)), Curve((2.20, 0.50), (2.08, 0.45), (2.01, 0.32)),
] };

/// Gold, from the top of the siger to its lower edge, and what is engraved in it.
pub const GOLD: u32 = 0xffffdc7c;
pub const BRASS: u32 = 0xffc98318;
const ENGRAVED: u32 = 0xff8a5208;
/// The red of Lampung's weddings, to put gold on.
pub const RED: u32 = 0xffa31d2d;
pub const WINE: u32 = 0xff560d1b;

/// `core` has no square root. This one is exact to the last few bits, which is more than edges need.
fn sqrt(x: f32) -> f32 {
    if x <= 0.0 { return 0.0 }
    let mut y = f32::from_bits((x.to_bits() >> 1) + 0x1fc0_0000);
    for _ in 0..3 { y = 0.5 * (y + x / y) }
    y
}

/// Turn a drawing into straight pieces.
fn straighten(pen: &[Pen]) -> Vec<(Point, Point)> {
    let (mut lines, mut p) = (vec![], (0.0, 0.0));
    for s in pen {
        match *s {
            At(x, y) => p = (x, y),
            To(x, y) => { lines.push((p, (x, y))); p = (x, y) }
            Curve(b, c, d) => {
                const N: usize = 14;
                let a = p;
                for i in 1..=N {
                    let t = i as f32 / N as f32;
                    let u = 1.0 - t;
                    let at = |a: f32, b: f32, c: f32, d: f32| u * u * u * a + 3.0 * u * u * t * b + 3.0 * u * t * t * c + t * t * t * d;
                    let q = (at(a.0, b.0, c.0, d.0), at(a.1, b.1, c.1, d.1));
                    lines.push((p, q));
                    p = q;
                }
            }
        }
    }
    lines
}

/// A drawing as straight pieces, to be measured quickly.
pub struct Strokes { lines: Vec<(Point, Point)>, width: f32 }

impl Strokes {
    pub fn new(d: &Drawing) -> Self { Strokes { lines: straighten(d.pen), width: d.width } }

    /// How far a point is from the edge of the nearest stroke; negative inside it.
    pub fn distance(&self, x: f32, y: f32) -> f32 {
        let mut near = f32::MAX;
        for &((x0, y0), (x1, y1)) in &self.lines {
            let (dx, dy, px, py) = (x1 - x0, y1 - y0, x - x0, y - y0);
            let t = ((px * dx + py * dy) / (dx * dx + dy * dy).max(1e-9)).clamp(0.0, 1.0);
            let (ex, ey) = (px - t * dx, py - t * dy);
            near = near.min(ex * ex + ey * ey);
        }
        sqrt(near) - self.width / 2.0
    }
}

pub fn blend(from: u32, to: u32, t: f32) -> u32 {
    let k = (t.clamp(0.0, 1.0) * 256.0) as u32;
    let mut out = 0xff00_0000;
    for s in [0, 8, 16] { out |= (((from >> s & 255) * (256 - k) + (to >> s & 255) * k) >> 8) << s }
    out
}

/// An area with an outline.
pub struct Shape(Vec<(Point, Point)>);

impl Shape {
    /// From the right half of its outline.
    fn mirrored(half: &[Pen]) -> Self {
        let mut l = straighten(half);
        l.extend(l.clone().iter().map(|((x0, y0), (x1, y1))| ((-x0, *y0), (-x1, *y1))));
        Shape(l)
    }
    /// The siger, or its version with five points for very small sizes.
    pub fn siger(small: bool) -> Self { Self::mirrored(if small { &SMALL } else { &HALF }) }
    /// What is engraved in the large one.
    pub fn engraving() -> Self {
        let mut s = Self::mirrored(&ARCH);
        // A quarter of a circle is close to a curve with its handles this far out.
        const K: f32 = 0.5523;
        let mut dot = |x: f32, y: f32, r: f32| {
            let k = K * r;
            s.0.extend(straighten(&[At(x, y - r), Curve((x + k, y - r), (x + r, y - k), (x + r, y)), Curve((x + r, y + k), (x + k, y + r), (x, y + r)),
                Curve((x - k, y + r), (x - r, y + k), (x - r, y)), Curve((x - r, y - k), (x - k, y - r), (x, y - r))]));
        };
        for (x, y, r) in FLOWERS {
            dot(x, y, r * 0.30);
            for (u, v) in [(0.0, -1.0), (0.866, -0.5), (0.866, 0.5), (0.0, 1.0), (-0.866, 0.5), (-0.866, -0.5)] { dot(x + u * r * 0.70, y + v * r * 0.70, r * 0.30) }
        }
        s
    }

    /// Its outline, in straight pieces.
    pub fn lines(&self) -> &[(Point, Point)] { &self.0 }

    /// How much of each pixel it covers (0 to 255), `w` times `h` of them, with its 0, 0 at (`cx`, `cy`) and `size` pixels to 1.
    pub fn cover(&self, w: i32, h: i32, cx: f32, cy: f32, size: f32) -> Vec<u8> {
        /// Lines looked at in each row of pixels. Along a line the measure is exact.
        const LINES: i32 = 8;
        let (n, mut out) = (w.max(0) as usize, Vec::with_capacity((w.max(0) * h.max(0)) as usize));
        let (mut sum, mut cuts) = (vec![0.0f32; n + 1], Vec::<f32>::new());
        for y in 0..h {
            sum.fill(0.0);
            for i in 0..LINES {
                let v = (y as f32 + (i as f32 + 0.5) / LINES as f32 - cy) / size;
                cuts.clear();
                for &((x0, y0), (x1, y1)) in &self.0 { if (y0 <= v) != (y1 <= v) { cuts.push(((x0 + (v - y0) * (x1 - x0) / (y1 - y0)) * size + cx).clamp(0.0, w as f32)) } }
                cuts.sort_unstable_by(f32::total_cmp);
                for c in cuts.chunks_exact(2) {
                    let (a, b) = (c[0] as usize, c[1] as usize);
                    if a == b { sum[a] += c[1] - c[0]; continue }
                    sum[a] += (a + 1) as f32 - c[0];
                    for s in &mut sum[a + 1..b] { *s += 1.0 }
                    sum[b] += c[1] - b as f32;
                }
            }
            out.extend(sum[..n].iter().map(|s| (s / LINES as f32 * 255.0 + 0.5) as u8));
        }
        out
    }
}

/// The colour of the siger at this height of it.
pub fn gold(y: f32) -> u32 { blend(GOLD, BRASS, (y - TOP) / (BOTTOM - TOP)) }

/// How to paint a siger: for each pixel its colour and how much of it is covered (0 to 255).
/// `width` pixels wide around (`cx`, `cy`). Only the points up to `lit` from the middle shine (see `GROUPS`); the others are `dim`.
pub fn siger(w: i32, h: i32, cx: f32, cy: f32, width: f32, lit: f32, dim: impl Fn(u32) -> u32) -> Vec<(u32, u8)> {
    let (small, size) = (width < 40.0, width / 2.0);
    let cy = cy - (TOP + BOTTOM) / 2.0 * size;
    let shape = Shape::siger(small).cover(w, h, cx, cy, size);
    // Below this size the flowers would only be dirt.
    let lines = if width < 90.0 { vec![] } else { Shape::engraving().cover(w, h, cx, cy, size) };
    shape.iter().enumerate().map(|(i, a)| {
        let (x, y) = (((i as i32 % w) as f32 + 0.5 - cx) / size, ((i as i32 / w) as f32 + 0.5 - cy) / size);
        let mut c = gold(y);
        if let Some(l) = lines.get(i) { c = blend(c, ENGRAVED, *l as f32 / 255.0 * 0.75) }
        let x = if x < 0.0 { -x } else { x };
        // The light fades out over a tenth of the half, so that it does not cut through the band.
        (if lit >= 1.0 { c } else if lit <= 0.0 { dim(c) } else { blend(dim(c), c, (lit - x) * 10.0 + 0.5) }, *a)
    }).collect()
}

/// The start-up picture: the siger and the name on black, in the middle of a screen. The siger is dark at first, and its
/// points light up from the middle outwards while the system is loaded.
/// Black because that is what a screen shows while the kernel changes its mode, and what is behind the firmware's letters.
pub struct Splash { pub x: i32, pub y: i32, pub w: i32, pub h: i32, unit: f32 }

/// The same colours as in `u32` pixels: 0xffRRGGBB.
pub const BLACK: u32 = 0xff000000;

impl Splash {
    pub fn new(screen_w: i32, screen_h: i32) -> Self {
        // Sizes are for a screen of 800 lines, and follow its height.
        let unit = (screen_h.min(screen_w) as f32 / 800.0).clamp(0.5, 4.0);
        let (w, h) = ((300.0 * unit) as i32, (320.0 * unit) as i32);
        Splash { x: (screen_w - w) / 2, y: (screen_h - h) / 2, w, h, unit }
    }

    /// `w` times `h` pixels, to be put at (`x`, `y`): the name, and the siger with this much `done` (0 to 1). Everything around them is black.
    pub fn picture(&self, done: f32) -> Vec<u32> {
        let mut px = vec![BLACK; (self.w * self.h) as usize];
        let (k, name) = (self.unit, Strokes::new(&NAME));
        let (cx, cy, size) = (self.w as f32 / 2.0, 252.0 * k, 38.0 * k);
        for y in 0..self.h {
            let v = (y as f32 + 0.5 - cy) / size;
            if !(-0.7..=1.0).contains(&v) { continue }
            for x in 0..self.w {
                let a = 0.5 - name.distance((x as f32 + 0.5 - cx) / size, v) * size;
                if a > 0.0 { px[(y * self.w + x) as usize] = blend(BLACK, 0xfffaf4e6, a) }
            }
        }
        let (x, y, w, h, siger) = self.siger(done);
        for r in 0..h { let at = ((y - self.y + r) * self.w + x - self.x) as usize; px[at..at + w as usize].copy_from_slice(&siger[(r * w) as usize..((r + 1) * w) as usize]) }
        px
    }

    /// The siger with this much `done`: where it goes, its size and its pixels.
    pub fn siger(&self, done: f32) -> (i32, i32, i32, i32, Vec<u32>) {
        let width = 236.0 * self.unit;
        let (w, h) = (width as i32 + 4, (width * (BOTTOM - TOP) / 2.0) as i32 + 4);
        // One group of points after the other. The last one waits for the desktop.
        let lit = match (done.clamp(0.0, 1.0) * 4.0) as usize { 0 => 0.0, n => GROUPS[n - 1] };
        let px = siger(w, h, w as f32 / 2.0, h as f32 / 2.0, width, lit, |c| blend(BLACK, c, 0.26));
        (self.x + (self.w - w) / 2, self.y + (24.0 * self.unit) as i32, w, h, px.into_iter().map(|(c, a)| blend(BLACK, c, a as f32 / 255.0)).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn square_roots() { for x in [1e-6f32, 0.01, 0.5, 1.0, 2.0, 3.7, 1e4] { let r = sqrt(x); assert!((r * r - x).abs() <= x * 1e-5, "{x}: {r}") } assert_eq!(sqrt(0.0), 0.0) }

    #[test]
    fn the_name_is_in_the_middle() {
        let ends: Vec<f32> = Strokes::new(&NAME).lines.iter().flat_map(|l| [l.0 .0, l.1 .0]).collect();
        let (a, b) = ends.iter().fold((f32::MAX, f32::MIN), |m, x| (m.0.min(*x), m.1.max(*x)));
        assert!((a + b).abs() < 0.03, "{a} to {b}");
    }

    /// The places where an outline turns from up to down, seen from the left.
    fn points(small: bool) -> usize {
        let (w, h, size) = (800, 500, 390.0);
        let px = Shape::siger(small).cover(w, h, 400.0, 260.0, size);
        let tops: Vec<i32> = (0..w).map(|x| (0..h).find(|y| px[(y * w + x) as usize] > 127).unwrap_or(h)).collect();
        // A point is higher than everything within 12 pixels.
        (12..w as usize - 12).filter(|&x| tops[x] < h && tops[x - 12..x].iter().all(|t| *t > tops[x]) && tops[x + 1..=x + 12].iter().all(|t| *t >= tops[x])).count()
    }
    #[test]
    fn nine_points() { assert_eq!((points(false), points(true)), (9, 5)) }

    #[test]
    fn the_siger_is_symmetrical_and_as_large_as_it_says() {
        for (small, w, h, size) in [(false, 402, 252, 200.0), (true, 38, 26, 18.0)] {
            let px = Shape::siger(small).cover(w, h, w as f32 / 2.0, h as f32 / 2.0 + 0.01 * size, size);
            for y in 0..h { for x in 0..w { let (a, b) = (px[(y * w + x) as usize], px[(y * w + w - 1 - x) as usize]); assert!(a.abs_diff(b) <= 1, "{x},{y}: {a} and {b}") } }
            for x in 0..w { assert!(px[x as usize] < 90 && px[((h - 1) * w + x) as usize] < 90, "cut off at {x}") }
            for y in 0..h { assert_eq!(px[(y * w) as usize], 0) }
            assert!(px.iter().any(|p| *p == 255));
        }
    }

    #[test]
    fn covers_exactly_what_is_inside() {
        let square = Shape(vec![((0.0, 0.0), (1.0, 0.0)), ((1.0, 0.0), (1.0, 1.0)), ((1.0, 1.0), (0.0, 1.0)), ((0.0, 1.0), (0.0, 0.0))]);
        assert_eq!(square.cover(4, 3, 0.5, 1.0, 2.0), [0, 0, 0, 0, 128, 255, 128, 0, 128, 255, 128, 0]);
        assert_eq!(square.cover(2, 2, -5.0, -5.0, 20.0), [255; 4], "larger than the picture");
        assert!(square.cover(0, 0, 0.0, 0.0, 1.0).is_empty());
    }

    #[test]
    fn splash_stays_on_the_screen() {
        for (w, h) in [(640, 480), (800, 1280), (1280, 800), (1920, 1080), (3840, 2160)] {
            let s = Splash::new(w, h);
            assert!(s.x >= 0 && s.y >= 0 && s.x + s.w <= w && s.y + s.h <= h, "{w}x{h}");
            let px = s.picture(0.5);
            assert_eq!(px.len(), (s.w * s.h) as usize);
            assert!(px.iter().any(|p| *p != BLACK) && px[..s.w as usize].iter().all(|p| *p == BLACK));
            let (x, y, bw, bh, part) = s.siger(0.5);
            assert!(x >= s.x && y >= s.y && x + bw <= s.x + s.w && y + bh <= s.y + s.h && part.len() == (bw * bh) as usize);
        }
    }

    #[test]
    fn the_points_light_up() {
        let s = Splash::new(1280, 800);
        let lit = |d: f32| s.siger(d).4.iter().filter(|p| **p >> 16 & 255 > 0x90).count();
        assert!(lit(0.0) == 0 && lit(0.3) < lit(0.6) && lit(0.6) < lit(1.0));
    }
}
