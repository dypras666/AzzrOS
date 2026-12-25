// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! Driving the desktop without a screen; set SHOTS=dir to keep pictures of it.
#![allow(dead_code)]
use desktop::{app::*, gfx::Canvas, wm::*};
use std::time::{Duration, Instant};

/// Let 400 ms pass, and on a slow machine as much more as the animations need to finish.
pub fn settle(d: &mut Desktop) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(400) || (d.busy() && start.elapsed() < Duration::from_secs(10)) {
        for (id, _) in d.fds() { d.readable(id) }
        d.tick();
        d.render();
        std::thread::sleep(Duration::from_millis(10));
    }
}
pub fn shot(c: &Canvas, name: &str) {
    let Ok(dir) = std::env::var("SHOTS") else { return };
    let f = std::fs::File::create(format!("{dir}/{name}.png")).unwrap();
    let mut e = png::Encoder::new(f, c.w as u32, c.h as u32);
    e.set_color(png::ColorType::Rgb);
    let data: Vec<u8> = c.px.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8]).collect();
    e.write_header().unwrap().write_image_data(&data).unwrap();
}
pub fn click(d: &mut Desktop, x: i32, y: i32) { d.pointer(x, y); d.button(true, false); d.button(false, false) }
pub fn keys(d: &mut Desktop, s: &str) { for c in s.chars() { d.key(if c == '\n' { Key::Enter } else { Key::Char(c) }) } }
pub fn cmd(d: &mut Desktop, k: Key) { d.set_mods(Mods { cmd: true, ..Default::default() }); d.key(k); d.set_mods(Mods::default()) }

/// Partial redraws must give exactly what a full redraw gives.
pub fn assert_damage_is_complete(d: &mut Desktop, what: &str) {
    let part = d.frame.px.clone();
    d.redraw_all();
    d.render();
    let bad = part.iter().zip(&d.frame.px).filter(|(a, b)| a != b).count();
    assert_eq!(bad, 0, "{what}: {bad} pixels were left stale");
}
