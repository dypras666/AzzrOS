// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! The start-up picture, taken over from the boot program and kept until the desktop is there to see.
use crate::gfx::*;

pub struct Opening { splash: brand::Splash, pub picture: Canvas }

impl Opening {
    pub fn new(w: i32, h: i32) -> Self {
        let splash = brand::Splash::new(w, h);
        let mut picture = Canvas::new(w, h);
        picture.px.fill(brand::BLACK);
        put(&mut picture, splash.x, splash.y, splash.w, splash.h, &splash.picture(0.0));
        Opening { splash, picture }
    }

    /// Light the siger up to here (0 to 1). Gives the part of the picture that this changes.
    pub fn progress(&mut self, done: f32) -> Rect {
        let (x, y, w, h, px) = self.splash.siger(done);
        put(&mut self.picture, x, y, w, h, &px);
        rect(x, y, w, h)
    }

    /// Into `out`: the picture turned into `next` this far (0 to 1).
    pub fn fade(&self, next: &Canvas, t: f32, out: &mut Canvas) {
        let t = t.clamp(0.0, 1.0);
        let k = (t * t * (3.0 - 2.0 * t) * 256.0) as u32;
        let part = |c: u32, k: u32| (((c & 0xff00ff) * k >> 8) & 0xff00ff) | ((c >> 8 & 0xff) * k & 0xff00);
        for ((o, a), b) in out.px.iter_mut().zip(&self.picture.px).zip(&next.px) { *o = 0xff00_0000 | (part(*a, 256 - k) + part(*b, k)) }
    }
}

fn put(c: &mut Canvas, x: i32, y: i32, w: i32, h: i32, px: &[u32]) {
    for (r, row) in px.chunks_exact(w as usize).take(h as usize).enumerate() {
        let at = ((y + r as i32) * c.w + x) as usize;
        c.px[at..at + w as usize].copy_from_slice(row);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fades_from_the_picture_to_the_desktop() {
        let mut o = Opening::new(1280, 800);
        let (mut next, mut out) = (Canvas::new(1280, 800), Canvas::new(1280, 800));
        next.px.fill(0xff3366cc);
        o.fade(&next, 0.0, &mut out);
        assert!(out.px == o.picture.px, "at first it is the picture");
        o.fade(&next, 1.0, &mut out);
        assert!(out.px == next.px, "at last it is the desktop");
        o.fade(&next, 0.5, &mut out);
        assert_eq!(out.px[0], 0xff193366, "half of it over black");
        let before = o.picture.px.clone();
        let r = o.progress(1.0);
        for y in 0..800 { for x in 0..1280 { if !r.contains(x, y) { assert_eq!(before[(y * 1280 + x) as usize], o.picture.px[(y * 1280 + x) as usize]) } } }
        assert!(before != o.picture.px);
    }
}
