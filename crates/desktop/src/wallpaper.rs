// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! Wallpapers are drawn, not stored: they cost no space and fit every screen.
use crate::gfx::*;

pub const NAMES: [&str; 4] = ["Senja", "Laguna", "Hutan", "Malam"];

struct Scene { sky: [Color; 3], hills: [Color; 5], sun: Color, sun_at: (f32, f32) }

const SCENES: [Scene; 4] = [
    Scene { sky: [0xff35406f, 0xffb8658a, 0xfff6b27a], hills: [0xffc77787, 0xff9a5b7f, 0xff6c4672, 0xff45345e, 0xff292645], sun: 0xffffe6bd, sun_at: (0.66, 0.47) },
    Scene { sky: [0xff2b7fb8, 0xff7cc4d9, 0xffe6f1e4], hills: [0xff8cc7cf, 0xff56a5b8, 0xff31809c, 0xff1f5f7f, 0xff15425f], sun: 0xfffffdf0, sun_at: (0.30, 0.30) },
    Scene { sky: [0xff8fb8a8, 0xffcfe0c4, 0xfff5efd3], hills: [0xffa9c7a4, 0xff7ba685, 0xff50826a, 0xff325f51, 0xff1d413b], sun: 0xfffffbe2, sun_at: (0.72, 0.26) },
    Scene { sky: [0xff0b1026, 0xff1b2850, 0xff3d4a7c], hills: [0xff2f3b69, 0xff232d56, 0xff192143, 0xff111731, 0xff0a0e21], sun: 0xffe9ecf7, sun_at: (0.76, 0.24) },
];

pub fn draw(which: usize, w: i32, h: i32) -> Canvas {
    let s = &SCENES[which.min(SCENES.len() - 1)];
    let mut c = Canvas::new(w, h);
    let (fw, fh) = (w as f32, h as f32);
    let mut seed = 0x9e37_79b9u32;
    let mut rnd = || { seed ^= seed << 13; seed ^= seed >> 17; seed ^= seed << 5; seed };
    let (sx, sy, sr) = (s.sun_at.0 * fw, s.sun_at.1 * fh, fh * 0.055);
    for y in 0..h {
        let t = y as f32 / fh / 0.75;
        let base = if t < 0.5 { mix(s.sky[0], s.sky[1], t * 2.0) } else { mix(s.sky[1], s.sky[2], t * 2.0 - 1.0) };
        for x in 0..w {
            let d = (x as f32 - sx).hypot(y as f32 - sy);
            let glow = 0.55 * (-d / (fh * 0.22)).exp();
            // A little noise hides banding in the long gradients.
            let n = (rnd() & 255) as f32 / 255.0 / 90.0;
            c.px[(y * w + x) as usize] = mix(base, s.sun, glow + n) | 0xff00_0000;
        }
    }
    if which == 3 {
        for _ in 0..220 {
            let (x, y, a) = (rnd() % w as u32, rnd() % (h as u32 * 6 / 10).max(1), 60 + rnd() % 180);
            c.circle(x as f32, y as f32, 0.5 + (rnd() % 10) as f32 / 14.0, with_alpha(0xffffffff, a));
        }
    }
    c.circle(sx, sy, sr, s.sun);
    for (i, col) in s.hills.iter().enumerate() {
        let k = i as f32;
        let level = fh * (0.56 + 0.095 * k);
        let amp = fh * (0.050 + 0.010 * k);
        for x in 0..w {
            let u = x as f32 / fh;
            let y = level + amp * ((u * (2.1 + 0.35 * k) + k * 2.4).sin() + 0.45 * (u * (5.3 - 0.4 * k) + k * 1.3).sin() + 0.12 * (u * 13.0 + k * 4.1).sin());
            let top = y.max(0.0) as i32;
            for yy in top..h {
                let depth = (yy as f32 - y) / (fh * 0.30);
                let shade = mix(mix(*col, s.sky[2], 0.16), *col, depth);
                let i = (yy * w + x) as usize;
                c.px[i] = if yy == top { mix(shade, c.px[i], y.fract()) } else { shade };
            }
        }
    }
    c
}
