// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! Connects to a remote screen, types a line, and leaves the picture in a file:
//! `remote rdp|vnc HOST[:PORT] USER PICTURE.ppm SECONDS [TEXT]`, with the password on standard input.
use desktop::wire::{Ask, Start, Tell};
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::time::{Duration, Instant};

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let mut password = String::new();
    std::io::stdin().read_line(&mut password).unwrap();
    let (mut ours, theirs) = UnixStream::pair().unwrap();
    let client = std::thread::spawn(move || net::remote::serve(theirs));
    let start = Start { windows: a[1] == "rdp", host: a[2].clone(), user: a[3].clone(), password: password.trim_end().into(), w: 1280, h: 800, known_hosts: std::env::temp_dir().join("sigeros-known-hosts").to_string_lossy().into() };
    ours.write_all(&Ask::Start(start).encode()).unwrap();
    ours.set_read_timeout(Some(Duration::from_millis(100))).unwrap();
    let (begin, seconds) = (Instant::now(), a[5].parse::<f32>().unwrap());
    let (mut w, mut h, mut px, mut buf, mut at) = (0usize, 0usize, vec![], vec![], 0);
    let (mut parts, mut typed) = (0, a.get(6).is_none());
    let mut b = vec![0; 1 << 16];
    while begin.elapsed().as_secs_f32() < seconds {
        match ours.read(&mut b) { Ok(0) => break, Ok(n) => buf.extend(&b[..n]), Err(_) => {} }
        while let Some(t) = Tell::next(&buf, &mut at).unwrap() {
            match t {
                Tell::Size(a, b) => { println!("size {a} x {b} after {:?}", begin.elapsed()); (w, h) = (a as usize, b as usize); px = vec![0u32; w * h] }
                Tell::Pixels { x, y, w: pw, h: ph, px: p } => {
                    parts += 1;
                    for r in 0..ph as usize { let to = (y as usize + r) * w + x as usize; px[to..to + pw as usize].copy_from_slice(&p[r * pw as usize..(r + 1) * pw as usize]) }
                }
                Tell::Failed(why, text) => println!("failed: {why:?} {text}"),
            }
        }
        buf.drain(..at); at = 0;
        if !typed && w > 0 && begin.elapsed().as_secs_f32() > seconds / 2.0 {
            typed = true;
            for c in a[6].chars() {
                let (code, shift) = if c == '\n' { (28, None) } else { net::keys::code(c as u32).unwrap() };
                if shift == Some(true) { ours.write_all(&Ask::Key { code: 42, down: true }.encode()).unwrap() }
                for down in [true, false] { ours.write_all(&Ask::Key { code, down }.encode()).unwrap() }
                if shift == Some(true) { ours.write_all(&Ask::Key { code: 42, down: false }.encode()).unwrap() }
            }
            for buttons in [0, 1, 0] { ours.write_all(&Ask::Pointer { x: 200, y: 150, buttons }.encode()).unwrap() }
        }
    }
    println!("{parts} parts");
    let mut out = format!("P6 {w} {h} 255\n").into_bytes();
    for p in &px { out.extend([(p >> 16) as u8, (p >> 8) as u8, *p as u8]) }
    if w > 0 { std::fs::write(&a[4], out).unwrap() }
    drop(ours);
    println!("client ended with {}", client.join().unwrap());
}
