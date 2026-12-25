// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! What is on the screen while nobody uses the computer: the time on black, or nothing at all.
//!
//! It is meant to cost nothing. The picture goes into the frame that is there anyway, in letters the lock screen has
//! already drawn, and changes once a minute. In between, the event loop sleeps instead of looking around several times a
//! second; with the screen off it sleeps until there is input.
use crate::gfx::*;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind { Clock, Off, Never }
/// Each kind, its name in the settings file, and its label.
pub const KINDS: [(Kind, &str, &str); 3] = [(Kind::Clock, "clock", "Jam"), (Kind::Off, "off", "Layar Mati"), (Kind::Never, "none", "Tidak Ada")];

const BLACK: Color = 0xff000000;

pub struct Saver { off: bool, clock: (String, String), stale: bool, turn: u32, /** What is not black yet. */ used: Rect }

fn millis() -> u64 { SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64) }

impl Saver {
    pub fn new(off: bool, screen: Rect) -> Self { Saver { off, clock: Default::default(), stale: true, turn: (millis() / 60_000) as u32, used: screen } }
    pub fn off(&self) -> bool { self.off }
    /// Whether there is something to paint.
    pub fn stale(&self) -> bool { self.stale }
    /// How long to sleep, in milliseconds as for `poll`: until the next minute, or for good.
    pub fn wait(&self) -> i32 { if self.off { -1 } else { (60_000 - millis() % 60_000) as i32 + 20 } }
    /// Takes the time and the date.
    pub fn tick(&mut self, clock: (String, String)) { if !self.off && clock != self.clock { self.clock = clock; self.stale = true } }

    /// Paint what has changed; returns where that is.
    pub fn draw(&mut self, f: &mut Canvas) -> Option<Rect> {
        if !std::mem::take(&mut self.stale) { return None }
        let old = std::mem::take(&mut self.used);
        f.fill(old, BLACK);
        if self.off { return Some(old) }
        let (time, date) = &self.clock;
        let (w, h) = (text_width(Face::Bold, 56.0, time).max(text_width(Face::Ui, 15.0, date)) + 8, 100);
        // Somewhere else every minute, evenly over the whole screen, so that nothing burns in.
        self.turn = self.turn.wrapping_add(1);
        let spot = |room: i32, k: u32| ((self.turn.wrapping_mul(k) as u64 * room.max(0) as u64) >> 32) as i32;
        let r = rect(spot(f.w - w, 0xc13f_a9a9), spot(f.h - h, 0x91e1_0da5), w, h);
        f.text_center(rect(r.x, r.y, w, 72), Face::Bold, 56.0, 0xffb4b6bc, time);
        f.text_center(rect(r.x, r.y + 72, w, 24), Face::Ui, 15.0, 0xff7c7e85, date);
        self.used = r;
        Some(old.union(&r))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn the_clock_leaves_nothing_behind() {
        for (w, h) in [(1280, 800), (640, 480), (100, 60)] {
            let mut f = Canvas::new(w, h);
            f.fill(f.bounds(), 0xffffffff);
            let mut s = Saver::new(false, f.bounds());
            for m in 0..200 {
                s.tick((format!("20:{:02}", m % 60), "Rab 24 Des".into()));
                let shown = f.px.clone();
                let d = s.draw(&mut f).unwrap();
                assert!(s.draw(&mut f).is_none(), "painted once");
                for (i, p) in f.px.iter().enumerate() {
                    let (x, y) = (i as i32 % w, i as i32 / w);
                    assert!(s.used.contains(x, y) || *p == BLACK, "{x},{y} is left over on {w}x{h}");
                    assert!(d.contains(x, y) || *p == shown[i], "{x},{y} changed without being reported");
                }
            }
        }
    }
    #[test] fn sleeping() {
        let b = rect(0, 0, 40, 30);
        assert!((20..=60_020).contains(&Saver::new(false, b).wait()));
        let (mut s, mut f) = (Saver::new(true, b), Canvas::new(40, 30));
        assert_eq!((s.wait(), s.draw(&mut f)), (-1, Some(b)));
        s.tick(("1".into(), "2".into()));
        assert!(!s.stale(), "a dark screen has no clock");
    }
}
