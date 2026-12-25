// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! Shows and steers a screen over VNC (RFB, RFC 6143), including the login that macOS adds to it.
use crate::keys;
use crate::remote::{connect, odd, wait, Failure, Link, Res};
use aes::cipher::{BlockCipherEncrypt, KeyInit};
use desktop::wire::{Ask, Reason, Start, Tell};
use md4::Digest;
use miniz_oxide::inflate::stream::{inflate, InflateState};
use miniz_oxide::{DataFormat, MZFlush, MZStatus};
use num_bigint::BigUint;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::os::fd::AsRawFd;

struct Net { s: TcpStream, buf: Vec<u8>, at: usize }
impl Net {
    fn new(s: TcpStream) -> Self { Net { s, buf: vec![], at: 0 } }
    fn waiting(&self) -> bool { self.at < self.buf.len() }
    fn take(&mut self, n: usize) -> Res<&[u8]> {
        if self.buf.len() - self.at < n {
            self.buf.drain(..self.at);
            self.at = 0;
            let mut b = vec![0; 65536];
            while self.buf.len() < n {
                let k = self.s.read(&mut b)?;
                if k == 0 { return Err(Failure(Reason::Ended, "the other computer closed the connection".into())) }
                self.buf.extend(&b[..k]);
            }
        }
        self.at += n;
        Ok(&self.buf[self.at - n..self.at])
    }
    fn u8(&mut self) -> Res<u8> { Ok(self.take(1)?[0]) }
    fn u16(&mut self) -> Res<u16> { let b = self.take(2)?; Ok(u16::from_be_bytes([b[0], b[1]])) }
    fn u32(&mut self) -> Res<u32> { let b = self.take(4)?; Ok(u32::from_be_bytes([b[0], b[1], b[2], b[3]])) }
    fn text(&mut self) -> Res<String> {
        let n = self.u32()? as usize;
        if n > 1 << 16 { return Err(odd("the answer is too long")) }
        Ok(String::from_utf8_lossy(self.take(n)?).into_owned())
    }
    fn skip(&mut self, mut n: usize) -> Res<()> { while n > 0 { let k = n.min(65536); self.take(k)?; n -= k } Ok(()) }
    fn send(&mut self, b: &[u8]) -> Res<()> { Ok(self.s.write_all(b)?) }
}

/// The answer to a VNC challenge. Only eight characters count, and the bits of each go in backwards.
pub fn vnc_answer(password: &str, challenge: &[u8; 16]) -> [u8; 16] {
    let mut key = [0u8; 8];
    for (k, p) in key.iter_mut().zip(password.bytes()) { *k = p.reverse_bits() }
    let des = des::Des::new(&key.into());
    let mut out = *challenge;
    for b in out.chunks_exact_mut(8) { let mut x: [u8; 8] = b.try_into().expect("8 bytes"); let y = (&mut x).into(); des.encrypt_block(y); b.copy_from_slice(&x) }
    out
}

/// What macOS asks for: a key agreed by Diffie-Hellman, then name and password encrypted with it.
fn mac_answer(generator: u16, prime: &[u8], theirs: &[u8], user: &str, password: &str) -> Option<Vec<u8>> {
    let p = BigUint::from_bytes_be(prime);
    // Weaker numbers than macOS uses would give the password away to a listener.
    if p.bits() < 1000 { return None }
    let secret = BigUint::from_bytes_be(&crate::random::<64>());
    let padded = |n: BigUint| { let b = n.to_bytes_be(); let mut v = vec![0; prime.len().saturating_sub(b.len())]; v.extend(b); v };
    let ours = padded(BigUint::from(generator).modpow(&secret, &p));
    let shared = padded(BigUint::from_bytes_be(theirs).modpow(&secret, &p));
    let key: [u8; 16] = md5::Md5::digest(&shared).into();
    let mut b: [u8; 128] = crate::random();
    for (at, s) in [(0, user), (64, password)] { let n = s.len().min(63); b[at..at + n].copy_from_slice(&s.as_bytes()[..n]); b[at + n] = 0 }
    let aes = aes::Aes128::new(&key.into());
    for c in b.chunks_exact_mut(16) { let mut x: [u8; 16] = c.try_into().expect("16 bytes"); aes.encrypt_block((&mut x).into()); c.copy_from_slice(&x) }
    Some([&b[..], &ours].concat())
}

fn login(n: &mut Net, s: &Start) -> Res<(u16, u16)> {
    let v = n.take(12)?.to_vec();
    let minor = std::str::from_utf8(&v).ok().and_then(|t| t.strip_prefix("RFB 003.")).and_then(|t| t.trim_end().parse::<u32>().ok()).ok_or_else(|| Failure(Reason::Unsupported, "this is not a VNC server".into()))?;
    let minor = match minor { 8.. => 8, 7 => 7, _ => 3 };
    n.send(format!("RFB 003.00{minor}\n").as_bytes())?;
    let offered = if minor == 3 { vec![n.u32()? as u8] } else { let k = n.u8()? as usize; n.take(k)?.to_vec() };
    if offered.is_empty() || offered == [0] { return Err(odd(n.text()?)) }
    const NONE: u8 = 1; const PASSWORD: u8 = 2; const MAC: u8 = 30;
    // With a user name the Mac's own accounts are meant, without one its separate VNC password.
    let wish = if s.user.is_empty() { [NONE, PASSWORD, MAC] } else { [MAC, NONE, PASSWORD] };
    let kind = wish.into_iter().find(|k| offered.contains(k)).ok_or_else(|| Failure(Reason::Unsupported, format!("no known way to sign in, only {offered:?}")))?;
    if kind == MAC && s.user.is_empty() { return Err(Failure(Reason::Login, "a user name is needed".into())) }
    if minor > 3 { n.send(&[kind])? }
    match kind {
        PASSWORD => { let c: [u8; 16] = n.take(16)?.try_into().expect("16 bytes"); n.send(&vnc_answer(&s.password, &c))? }
        MAC => {
            let (g, len) = (n.u16()?, n.u16()? as usize);
            if len > 1024 { return Err(odd("the login key is too long")) }
            let b = n.take(len * 2)?.to_vec();
            let a = mac_answer(g, &b[..len], &b[len..], &s.user, &s.password).ok_or_else(|| Failure(Reason::Unsupported, "the login of this server is too weak".into()))?;
            n.send(&a)?
        }
        _ => {}
    }
    if (kind != NONE || minor == 8) && n.u32()? != 0 {
        let why = if minor == 8 { n.text().unwrap_or_default() } else { String::new() };
        return Err(Failure(Reason::Login, why));
    }
    n.send(&[1])?;
    let size = (n.u16()?, n.u16()?);
    n.skip(16)?;
    n.text()?;
    Ok(size)
}

const RAW: i32 = 0; const COPY: i32 = 1; const ZRLE: i32 = 16; const SIZE: i32 = -223; const CURSOR: i32 = -239;

struct Screen { w: usize, h: usize, px: Vec<u32>, zip: Box<InflateState> }
impl Screen {
    fn resize(&mut self, w: u16, h: u16) -> Res<()> {
        (self.w, self.h) = (w as usize, h as usize);
        if self.w * self.h > 64 << 20 || self.w == 0 || self.h == 0 { return Err(odd(format!("a screen of {w} x {h} cannot be shown"))) }
        self.px = vec![0xff000000; self.w * self.h];
        Ok(())
    }
    fn row(&mut self, x: usize, y: usize, w: usize) -> &mut [u32] { let a = y * self.w + x; &mut self.px[a..a + w] }
    fn part(&self, x: u16, y: u16, w: u16, h: u16) -> Tell {
        let mut px = Vec::with_capacity(w as usize * h as usize);
        for r in y as usize..(y + h) as usize { let a = r * self.w + x as usize; px.extend(&self.px[a..a + w as usize]) }
        Tell::Pixels { x, y, w, h, px }
    }
    fn unzip(&mut self, data: &[u8], most: usize) -> Res<Vec<u8>> {
        let (mut out, mut used) = (vec![], 0);
        let mut b = vec![0; 1 << 16];
        loop {
            let r = inflate(&mut self.zip, &data[used..], &mut b, MZFlush::Sync);
            used += r.bytes_consumed;
            out.extend(&b[..r.bytes_written]);
            if out.len() > most { return Err(odd("the picture is larger than it should be")) }
            match r.status {
                Ok(MZStatus::Ok) if r.bytes_written == b.len() || used < data.len() => if r.bytes_consumed == 0 && r.bytes_written == 0 { return Err(odd("the picture is damaged")) },
                Ok(_) => return Ok(out),
                // Nothing left to do is reported as an error of its own.
                Err(miniz_oxide::MZError::Buf) if used == data.len() => return Ok(out),
                Err(_) => return Err(odd("the picture is damaged")),
            }
        }
    }
    fn zrle(&mut self, data: &[u8], x: usize, y: usize, w: usize, h: usize) -> Res<()> {
        let b = self.unzip(data, w * h * 5 + (1 << 16))?;
        self.tiles(&b, x, y, w, h).ok_or_else(|| odd("the picture is damaged"))
    }
    fn tiles(&mut self, b: &[u8], x: usize, y: usize, w: usize, h: usize) -> Option<()> {
        let mut i = 0;
        let mut byte = || { i += 1; b.get(i - 1).copied() };
        fn pixel(byte: &mut impl FnMut() -> Option<u8>) -> Option<u32> { let (b, g, r) = (byte()?, byte()?, byte()?); Some(0xff000000 | (r as u32) << 16 | (g as u32) << 8 | b as u32) }
        fn run(byte: &mut impl FnMut() -> Option<u8>) -> Option<usize> { let mut n = 1; loop { let k = byte()?; n += k as usize; if k != 255 { return Some(n) } } }
        let mut tile = [0u32; 64 * 64];
        for ty in (0..h).step_by(64) {
            for tx in (0..w).step_by(64) {
                let (tw, th) = ((w - tx).min(64), (h - ty).min(64));
                let area = &mut tile[..tw * th];
                let kind = byte()?;
                let mut palette = [0u32; 128];
                let colours = (kind & 127) as usize;
                match kind {
                    0 => for p in area.iter_mut() { *p = pixel(&mut byte)? },
                    1 => { let p = pixel(&mut byte)?; area.fill(p) }
                    2..=16 => {
                        for p in &mut palette[..colours] { *p = pixel(&mut byte)? }
                        let bits = match colours { 2 => 1, 3 | 4 => 2, _ => 4 };
                        for row in area.chunks_exact_mut(tw) {
                            let (mut have, mut cur) = (0, 0u8);
                            for p in row { if have == 0 { cur = byte()?; have = 8 } have -= bits; *p = palette[(cur >> have & ((1 << bits) - 1)) as usize] }
                        }
                    }
                    128 => { let mut at = 0; while at < area.len() { let p = pixel(&mut byte)?; let n = run(&mut byte)?; area.get_mut(at..at + n)?.fill(p); at += n } }
                    130.. => {
                        for p in &mut palette[..colours] { *p = pixel(&mut byte)? }
                        let mut at = 0;
                        while at < area.len() { let k = byte()?; let n = if k & 128 != 0 { run(&mut byte)? } else { 1 }; area.get_mut(at..at + n)?.fill(palette[(k & 127) as usize]); at += n }
                    }
                    _ => return None,
                }
                for r in 0..th { self.row(x + tx, y + ty + r, tw).copy_from_slice(&tile[r * tw..(r + 1) * tw]) }
            }
        }
        Some(())
    }
}

pub fn run(link: &mut Link, start: &Start) -> Res<()> {
    let mut n = Net::new(connect(&start.host, 5900)?);
    let (w, h) = login(&mut n, start)?;
    let mut s = Screen { w: 0, h: 0, px: vec![], zip: InflateState::new_boxed(DataFormat::Zlib) };
    s.resize(w, h)?;
    link.tell(&Tell::Size(w, h))?;
    let mut hello = vec![0, 0, 0, 0, 32, 24, 0, 1, 0, 255, 0, 255, 0, 255, 16, 8, 0, 0, 0, 0];
    let encodings = [ZRLE, COPY, RAW, SIZE, CURSOR];
    hello.extend([2, 0, 0, encodings.len() as u8]);
    for e in encodings { hello.extend(e.to_be_bytes()) }
    n.send(&hello)?;
    let request = |fresh: bool, s: &Screen| { let mut b = vec![3, !fresh as u8, 0, 0, 0, 0]; b.extend((s.w as u16).to_be_bytes()); b.extend((s.h as u16).to_be_bytes()); b };
    n.send(&request(true, &s))?;
    let mut hands = Hands::default();
    loop {
        if !n.waiting() { wait([n.s.as_raw_fd(), link.fd()], -1) }
        // The desktop hanging up is the normal end.
        let Ok(asked) = link.asked() else { return Ok(()) };
        let mut b = vec![];
        for a in &asked { hands.translate(a, &mut b) }
        if !b.is_empty() { n.send(&b)? }
        if !n.waiting() {
            let mut p = libc::pollfd { fd: n.s.as_raw_fd(), events: libc::POLLIN, revents: 0 };
            if unsafe { libc::poll(&mut p, 1, 0) } <= 0 { continue }
        }
        match n.u8()? {
            0 => {
                n.u8()?;
                let (count, mut fresh) = (n.u16()?, false);
                for _ in 0..count {
                    let (x, y, w, h, kind) = (n.u16()?, n.u16()?, n.u16()?, n.u16()?, n.u32()? as i32);
                    let (ux, uy, uw, uh) = (x as usize, y as usize, w as usize, h as usize);
                    match kind {
                        SIZE => { s.resize(w, h)?; link.tell(&Tell::Size(w, h))?; fresh = true; continue }
                        CURSOR => { n.skip(uw * uh * 4 + uw.div_ceil(8) * uh)?; continue }
                        _ => {}
                    }
                    if ux + uw > s.w || uy + uh > s.h { return Err(odd("the picture does not fit the screen")) }
                    if w == 0 || h == 0 { if kind == ZRLE { let k = n.u32()? as usize; n.skip(k)? } continue }
                    match kind {
                        RAW => for r in uy..uy + uh {
                            let b = n.take(uw * 4)?;
                            for (p, c) in s.row(ux, r, uw).iter_mut().zip(b.chunks_exact(4)) { *p = 0xff000000 | u32::from_le_bytes([c[0], c[1], c[2], 0]) }
                        },
                        COPY => {
                            let (fx, fy) = (n.u16()? as usize, n.u16()? as usize);
                            if fx + uw > s.w || fy + uh > s.h { return Err(odd("the picture does not fit the screen")) }
                            // Lines that overlap have to be moved in the order that does not overwrite them first.
                            let mut lines: Vec<usize> = (0..uh).collect();
                            if fy < uy { lines.reverse() }
                            for r in lines { let from = (fy + r) * s.w + fx; let to = (uy + r) * s.w + ux; s.px.copy_within(from..from + uw, to) }
                        }
                        ZRLE => {
                            let k = n.u32()? as usize;
                            if k > uw * uh * 5 + (1 << 16) { return Err(odd("the picture is larger than it should be")) }
                            let d = n.take(k)?.to_vec();
                            s.zrle(&d, ux, uy, uw, uh)?;
                        }
                        k => return Err(odd(format!("unknown picture format {k}"))),
                    }
                    link.tell(&s.part(x, y, w, h))?;
                }
                n.send(&request(fresh, &s))?;
            }
            1 => { n.skip(3)?; let k = n.u16()? as usize; n.skip(k * 6)? }
            2 => {}
            3 => { n.skip(3)?; let k = n.u32()? as usize; n.skip(k)? }
            k => return Err(odd(format!("unknown message {k}"))),
        }
    }
}

/// Keyboard and pointer, as VNC wants them.
#[derive(Default)]
struct Hands { x: u16, y: u16, buttons: u8, shift: bool, caps: bool, down: Vec<(u16, u32)> }
impl Hands {
    fn pointer(&self, buttons: u8, out: &mut Vec<u8>) { out.extend([5, buttons]); out.extend(self.x.to_be_bytes()); out.extend(self.y.to_be_bytes()) }
    fn translate(&mut self, a: &Ask, out: &mut Vec<u8>) {
        match *a {
            Ask::Pointer { x, y, buttons } => { (self.x, self.y, self.buttons) = (x, y, buttons & 7); self.pointer(self.buttons, out) }
            Ask::Wheel(d) => for _ in 0..d.unsigned_abs().min(10) { let b = if d > 0 { 8 } else { 16 }; self.pointer(self.buttons | b, out); self.pointer(self.buttons, out) },
            // Capital letters are sent as such, so the other side must not lock them as well.
            Ask::Key { code: keys::CAPS_LOCK, down } => self.caps ^= down,
            Ask::Key { code, down } => {
                if code == keys::LEFT_SHIFT || code == 54 { self.shift = down }
                // A key is let go under the name it was pressed with, even if Shift has changed since.
                let held = self.down.iter().position(|k| k.0 == code);
                let symbol = match held { Some(i) => self.down[i].1, None => match keys::symbol(code, self.shift, self.caps) { Some(s) => s, None => return } };
                match (down, held) { (true, None) => self.down.push((code, symbol)), (false, Some(i)) => { self.down.remove(i); } (false, None) => return, _ => {} }
                out.extend([4, down as u8, 0, 0]);
                out.extend(symbol.to_be_bytes());
            }
            Ask::Start(_) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn known_challenge() {
        // DES of zeros with a zero key is a published value.
        assert_eq!(vnc_answer("", &[0; 16]), *b"\x8c\xa6\x4d\xe9\xc1\xb1\x23\xa7\x8c\xa6\x4d\xe9\xc1\xb1\x23\xa7");
    }
    #[test]
    fn letting_go_of_shift_first() {
        let (mut h, mut o) = (Hands::default(), vec![]);
        for (code, down) in [(42, true), (30, true), (42, false), (30, false)] { h.translate(&Ask::Key { code, down }, &mut o) }
        let symbols: Vec<(u8, u8)> = o.chunks(8).map(|c| (c[1], c[7])).collect();
        assert_eq!(symbols, [(1, 0xe1), (1, b'A'), (0, 0xe1), (0, b'A')]);
    }
    #[test]
    fn damaged_tiles_do_no_harm() {
        let mut s = Screen { w: 0, h: 0, px: vec![], zip: InflateState::new_boxed(DataFormat::Zlib) };
        assert!(s.resize(100, 70).is_ok());
        let mut seed = 1u32;
        for _ in 0..20000 {
            let n = 1 + (seed >> 8) as usize % 600;
            let b: Vec<u8> = (0..n).map(|_| { seed = seed.wrapping_mul(1664525).wrapping_add(1013904223); (seed >> 16) as u8 }).collect();
            let _ = s.tiles(&b, 0, 0, 100, 70);
        }
        assert!(s.zrle(&[0x78, 0x9c, 1, 2, 3], 0, 0, 10, 10).is_err());
    }
}
