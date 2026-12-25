//! Application icons, drawn at the exact size they are shown at.
use crate::{app::AppKind, gfx::*};
use std::{cell::RefCell, collections::HashMap, rc::Rc};

thread_local!(static CACHE: RefCell<HashMap<(AppKind, i32), Rc<Canvas>>> = RefCell::default());

pub fn icon(kind: AppKind, size: i32) -> Rc<Canvas> {
    CACHE.with(|c| c.borrow_mut().entry((kind, size)).or_insert_with(|| Rc::new(draw(kind, size))).clone())
}

/// Icons that came with programs may have changed.
pub fn forget() { CACHE.with_borrow_mut(|c| c.clear()) }

fn draw(kind: AppKind, size: i32) -> Canvas {
    if let AppKind::Ext(i) = kind {
        if let Some(p) = crate::programs::get(i).and_then(|p| p.picture()) { return crate::png::scaled(&p, size) }
    }
    let mut c = Canvas::new(size, size);
    let k = size as f32 / 100.0;
    let p = |v: f32| v * k;
    let i = |v: f32| (v * k).round() as i32;
    let r = |x: f32, y: f32, w: f32, h: f32| rect(i(x), i(y), i(x + w) - i(x), i(y + h) - i(y));
    let body = r(4.0, 4.0, 92.0, 92.0);
    let mut base = |top, bot| c.rrect_grad(body, i(21.0), top, bot);
    const W: Color = 0xffffffff;
    match kind {
        AppKind::Files => {
            base(0xfff7c65b, 0xffe8952f);
            c.rrect(r(20.0, 27.0, 28.0, 20.0), i(5.0), 0xffb96a17);
            c.rrect(r(20.0, 33.0, 60.0, 42.0), i(6.0), 0xffb96a17);
            c.rrect(r(26.0, 38.0, 48.0, 20.0), i(3.0), W);
            c.rrect_grad(r(20.0, 45.0, 60.0, 31.0), i(6.0), 0xfffff1cf, 0xffffdc93);
        }
        AppKind::Terminal => {
            base(0xff3c4150, 0xff181b24);
            c.line(p(25.0), p(35.0), p(42.0), p(49.0), p(8.0), 0xff7ee2a8);
            c.line(p(42.0), p(49.0), p(25.0), p(63.0), p(8.0), 0xff7ee2a8);
            c.line(p(51.0), p(66.0), p(74.0), p(66.0), p(8.0), W);
        }
        AppKind::Editor => {
            base(0xfffdfdfd, 0xffdfe3ea);
            for (n, w) in [46.0, 52.0, 36.0, 48.0, 24.0].iter().enumerate() {
                c.rrect(r(22.0, 24.0 + 12.0 * n as f32, *w, 5.0), i(2.0), 0xffa9b1bf);
            }
            c.line(p(50.0), p(76.0), p(77.0), p(41.0), p(11.0), 0xffef7d3c);
            c.line(p(46.0), p(81.0), p(50.0), p(76.0), p(5.0), 0xff3a3d46);
        }
        AppKind::Calc => {
            base(0xff5d6472, 0xff333843);
            c.rrect(r(21.0, 19.0, 58.0, 17.0), i(4.0), 0xffcfe8d6);
            for y in 0..3 { for x in 0..4 {
                let col = if x == 3 { 0xfff39a3d } else { 0xffe8eaee };
                c.circle(p(27.5 + 15.0 * x as f32), p(48.0 + 14.5 * y as f32), p(5.4), col);
            } }
        }
        AppKind::Monitor => {
            base(0xff20383d, 0xff0f1d22);
            for n in 1..4 { c.line(p(16.0), p(20.0 + 15.0 * n as f32), p(84.0), p(20.0 + 15.0 * n as f32), p(1.2), 0x30ffffff) }
            let pts = [(15.0, 56.0), (31.0, 56.0), (39.0, 35.0), (50.0, 74.0), (60.0, 46.0), (66.0, 56.0), (85.0, 56.0)];
            for w in pts.windows(2) { c.line(p(w[0].0), p(w[0].1), p(w[1].0), p(w[1].1), p(6.0), 0xff56e0c2) }
        }
        AppKind::Network => {
            base(0xff4fb3d9, 0xff2565b5);
            for (x0, y0, x1, y1) in [(50.0, 38.0, 50.0, 54.0), (28.0, 54.0, 72.0, 54.0), (28.0, 54.0, 28.0, 66.0), (72.0, 54.0, 72.0, 66.0)] { c.line(p(x0), p(y0), p(x1), p(y1), p(5.0), 0xffd6ecff) }
            for (x, y) in [(36.0, 20.0), (15.0, 60.0), (57.0, 60.0)] { c.rrect(r(x, y, 28.0, 21.0), i(5.0), W) }
        }
        AppKind::Remote => {
            base(0xff6f63c9, 0xff3b3286);
            screen(&mut c, i(18.0), i(20.0), i(64.0));
            c.line(p(40.0), p(56.0), p(60.0), p(36.0), p(6.0), W);
            c.line(p(46.0), p(36.0), p(60.0), p(36.0), p(6.0), W);
            c.line(p(60.0), p(36.0), p(60.0), p(50.0), p(6.0), W);
        }
        AppKind::Settings => {
            base(0xffb9bfca, 0xff7b8290);
            for (y, x, col) in [(32.0, 62.0, 0xff2f6fed), (50.0, 36.0, 0xffe0692f), (68.0, 55.0, 0xff2f9e5b)] {
                c.line(p(23.0), p(y), p(77.0), p(y), p(6.0), 0xffeef0f4);
                c.circle(p(x), p(y), p(9.0), W);
                c.circle(p(x), p(y), p(5.0), col);
            }
        }
        AppKind::Packages => {
            base(0xff8f7bd8, 0xff5b46a8);
            c.rrect(r(24.0, 34.0, 52.0, 42.0), i(5.0), 0xffe9d9b8);
            c.rrect(r(20.0, 24.0, 60.0, 16.0), i(4.0), 0xffd3b987);
            c.rrect(r(43.0, 24.0, 14.0, 26.0), i(2.0), 0xffb08f58);
        }
        // Installed without a picture of its own.
        AppKind::Ext(_) => { base(0xff6aa3a0, 0xff35696b); c.rrect(r(24.0, 26.0, 52.0, 48.0), i(6.0), W); c.rrect(r(24.0, 26.0, 52.0, 14.0), i(6.0), 0xffbfe0dd); }
        AppKind::About => { base(0xff4a6fae, 0xff283f6d); logo(&mut c, p(50.0), p(50.0), p(27.0), W); }
    }
    c
}

/// The system mark: a chip with two hills on it.
pub fn logo(c: &mut Canvas, cx: f32, cy: f32, r: f32, col: Color) {
    let q = |v: f32| (v).round() as i32;
    for n in [-0.45, 0.0, 0.45] {
        for (x0, y0, x1, y1) in [(n, -1.0, n, -0.72), (n, 0.72, n, 1.0), (-1.0, n, -0.72, n), (0.72, n, 1.0, n)] {
            c.line(cx + x0 * r, cy + y0 * r, cx + x1 * r, cy + y1 * r, r * 0.17, col);
        }
    }
    let b = rect(q(cx - r * 0.74), q(cy - r * 0.74), q(r * 1.48), q(r * 1.48));
    c.rrect_outline(b, q(r * 0.3), (r * 0.17).max(1.2), col);
    c.line(cx - r * 0.40, cy + r * 0.34, cx - r * 0.08, cy - r * 0.18, r * 0.19, col);
    c.line(cx - r * 0.08, cy - r * 0.18, cx + r * 0.40, cy + r * 0.34, r * 0.19, col);
}

pub fn folder(c: &mut Canvas, x: i32, y: i32, s: i32) {
    c.rrect(rect(x, y + s / 8, s / 2, s / 3), s / 12, 0xffd98a26);
    c.rrect_grad(rect(x, y + s / 4, s, s * 5 / 8), s / 10, 0xfff8cb6c, 0xffeda63f);
}

pub fn file(c: &mut Canvas, x: i32, y: i32, s: i32) {
    let r = rect(x + s / 6, y + s / 16, s * 2 / 3, s * 7 / 8);
    c.rrect(r, s / 12, 0xfffbfbfd);
    c.rrect_outline(r, s / 12, 1.0, 0xffb4b8c2);
    for n in 0..3 { c.fill(rect(r.x + s / 8, r.y + s / 5 + n * s / 6, r.w - s / 4, (s / 24).max(1)), 0xffb4b8c2) }
}

pub fn screen(c: &mut Canvas, x: i32, y: i32, s: i32) {
    c.fill(rect(x + s * 3 / 8, y + s * 5 / 8, s / 4, s / 4), 0xff8d94a3);
    c.rrect(rect(x + s / 4, y + s * 13 / 16, s / 2, (s / 10).max(2)), s / 24, 0xff8d94a3);
    c.rrect(rect(x, y, s, s * 3 / 4), s / 10, 0xffc9ced9);
    let e = (s / 14).max(1);
    c.rrect_grad(rect(x + e, y + e, s - 2 * e, s * 3 / 4 - 2 * e), s / 16, 0xff5a94e8, 0xff2c5fb8);
}

/// The mouse pointer; its tip is one pixel in from the corner.
pub fn pointer() -> Canvas {
    let mut c = Canvas::new(20, 26);
    let pts = [(1.5, 1.5), (1.5, 19.0), (5.8, 15.2), (8.8, 22.0), (11.8, 20.7), (8.9, 14.0), (14.6, 13.6)];
    let inside = |x: f32, y: f32| {
        let mut r = false;
        for i in 0..pts.len() { let (a, b): ((f32, f32), (f32, f32)) = (pts[i], pts[(i + 1) % pts.len()]); if (a.1 > y) != (b.1 > y) && x < (b.0 - a.0) * (y - a.1) / (b.1 - a.1) + a.0 { r = !r } }
        r
    };
    let edge = |x: f32, y: f32| (0..pts.len()).map(|i| {
        let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let t = (((x - a.0) * dx + (y - a.1) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
        (x - a.0 - t * dx).hypot(y - a.1 - t * dy)
    }).fold(f32::MAX, f32::min);
    let b = c.bounds();
    let sd = |x: f32, y: f32| if inside(x, y) { -edge(x, y) } else { edge(x, y) };
    c.sdf(b, |x, y| sd(x, y) - 1.1, |_| 0xffffffff);
    c.sdf(b, sd, |_| 0xff111318);
    c
}
