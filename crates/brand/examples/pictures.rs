// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! Writes the logo as files, from the same outlines that SigerOS draws: `cargo run -p brand --example pictures` in the root of the repository.
use brand::{siger, Drawing, Pen, Shape, Splash, BLACK, BOTTOM, BRASS, GOLD, NAME, TOP};
use std::{fmt::Write, fs, io::BufWriter};

fn strokes(d: &Drawing, cx: f32, cy: f32, size: f32) -> String {
    let p = |x: f32, y: f32| format!("{:.2} {:.2}", cx + x * size, cy + y * size);
    let mut s = String::new();
    for t in d.pen {
        let _ = match *t { Pen::At(x, y) => write!(s, "M{}", p(x, y)), Pen::To(x, y) => write!(s, "L{}", p(x, y)), Pen::Curve(a, b, c) => write!(s, "C{} {} {}", p(a.0, a.1), p(b.0, b.1), p(c.0, c.1)) };
    }
    s
}

fn area(s: &Shape, cx: f32, cy: f32, size: f32) -> String {
    let (p, mut at, mut out) = (|(x, y): (f32, f32)| format!("{:.2} {:.2}", cx + x * size, cy + y * size), None, String::new());
    for (a, b) in s.lines() { if at != Some(*a) { let _ = write!(out, "M{}", p(*a)); } let _ = write!(out, "L{}", p(*b)); at = Some(*b) }
    out
}

fn svg(file: &str, w: u32, h: u32, body: &str) {
    let color = |c: u32| format!("#{:06x}", c & 0xffffff);
    let text = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {w} {h}\">\n  <title>SigerOS</title>\n  <linearGradient id=\"g\" x1=\"0\" y1=\"0\" x2=\"0\" y2=\"1\"><stop stop-color=\"{}\"/><stop offset=\"1\" stop-color=\"{}\"/></linearGradient>\n{body}</svg>\n", color(GOLD), color(BRASS));
    fs::write(file, text).unwrap();
    println!("{file}");
}

fn png(file: &str, w: i32, h: i32, bytes: &[u8]) {
    let mut e = png::Encoder::new(BufWriter::new(fs::File::create(file).unwrap()), w as u32, h as u32);
    e.set_color(png::ColorType::Rgba);
    e.set_depth(png::BitDepth::Eight);
    e.write_header().unwrap().write_image_data(bytes).unwrap();
    println!("{file}");
}

fn main() {
    let dir = "assets/brand";
    fs::create_dir_all(dir).unwrap();
    // Both halves of an outline meet in the middle, so filling by crossings needs them in one path.
    let mark = |cx: f32, cy: f32, size: f32| {
        let cy = cy - (TOP + BOTTOM) / 2.0 * size;
        format!("  <path fill=\"url(#g)\" fill-rule=\"evenodd\" d=\"{}\"/>\n  <path fill=\"#8a5208\" fill-opacity=\".75\" fill-rule=\"evenodd\" d=\"{}\"/>\n", area(&Shape::siger(false), cx, cy, size), area(&Shape::engraving(), cx, cy, size))
    };
    svg(&format!("{dir}/sigeros-mark.svg"), 256, 160, &mark(128.0, 80.0, 122.0));
    for (name, ink) in [("sigeros", "#2a1408"), ("sigeros-dark", "#faf4e6")] {
        let word = format!("  <path d=\"{}\" fill=\"none\" stroke-linecap=\"round\" stroke-linejoin=\"round\" stroke=\"{ink}\" stroke-width=\"{:.2}\"/>\n", strokes(&NAME, 470.0, 78.0, 72.0), NAME.width * 72.0);
        svg(&format!("{dir}/{name}.svg"), 680, 160, &(mark(128.0, 80.0, 120.0) + &word));
    }
    let (w, h) = (1024, 640);
    let px: Vec<u8> = siger(w, h, 512.0, 320.0, 980.0, 1.0, |c| c).into_iter().flat_map(|(c, a)| [(c >> 16) as u8, (c >> 8) as u8, c as u8, a]).collect();
    png(&format!("{dir}/sigeros-mark.png"), w, h, &px);

    let (w, h) = (1280, 800);
    let (s, mut screen) = (Splash::new(w, h), vec![BLACK; (w * h) as usize]);
    let px = s.picture(0.6);
    for r in 0..s.h { let at = ((s.y + r) * w + s.x) as usize; screen[at..at + s.w as usize].copy_from_slice(&px[(r * s.w) as usize..((r + 1) * s.w) as usize]) }
    png(&format!("{dir}/splash.png"), w, h, &screen.iter().flat_map(|c| [(c >> 16) as u8, (c >> 8) as u8, *c as u8, 255]).collect::<Vec<_>>());
}
