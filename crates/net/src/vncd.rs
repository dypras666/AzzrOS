// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! Shows this computer's screen to VNC viewers, and lets them use it (RFB, RFC 6143).
use crate::vnc::vnc_answer;
use crate::keys;
use desktop::gfx::Canvas;
use miniz_oxide::deflate::core::{create_comp_flags_from_zip_params, CompressorOxide};
use miniz_oxide::deflate::stream::deflate;
use miniz_oxide::MZFlush;
use std::io::{self, Read, Write};
use std::net::{IpAddr, TcpStream};
use std::os::fd::AsRawFd;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// What the viewers look at and act on.
pub trait Seat: Sync {
    /// Goes up whenever the picture changes.
    fn version(&self) -> u32;
    fn picture(&self, out: &mut Vec<u32>) -> (usize, usize);
    /// Called when somebody at this address has given the right password, or a wrong one.
    fn tried(&self, _from: IpAddr, _right: bool) {}
    /// Called when a viewer has signed in, and when it leaves.
    fn viewer(&self, came: bool);
    /// An evdev key code.
    fn key(&self, code: u16, down: bool);
    /// Bit 0 is the left button, bit 1 the middle one, bit 2 the right one.
    /// `usize::MAX` leaves the pointer where it is.
    fn pointer(&self, x: usize, y: usize, buttons: u8);
    fn wheel(&self, up: bool);
    /// False ends every connection.
    fn open(&self) -> bool;
}

const TILE: usize = 64;
/// More often than this nobody can tell the difference over a network.
const PACE: Duration = Duration::from_millis(33);
const RAW: i32 = 0; const ZRLE: i32 = 16; const SIZE: i32 = -223; const CURSOR: i32 = -239;

fn bad(s: &str) -> io::Error { io::Error::new(io::ErrorKind::InvalidData, s) }
fn be16(b: &[u8]) -> usize { (b[0] as usize) << 8 | b[1] as usize }
fn take<const N: usize>(s: &mut impl Read) -> io::Result<[u8; N]> { let mut b = [0; N]; s.read_exact(&mut b)?; Ok(b) }

/// How the viewer wants its pixels.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Format { bytes: usize, depth: u8, big: bool, max: [u16; 3], shift: [u8; 3] }
const NATIVE: Format = Format { bytes: 4, depth: 24, big: false, max: [255; 3], shift: [16, 8, 0] };
impl Format {
    fn parse(b: &[u8]) -> io::Result<Format> {
        let f = Format { bytes: b[0] as usize / 8, depth: b[1], big: b[2] != 0, max: [0, 2, 4].map(|i| be16(&b[4 + i..]) as u16), shift: [b[10], b[11], b[12]] };
        // Palettes went out with the nineties.
        if !matches!(b[0], 8 | 16 | 32) || b[3] == 0 || f.shift.iter().any(|s| *s > 31) { return Err(bad("unsupported pixel format")) }
        Ok(f)
    }
    fn wire(&self) -> [u8; 16] {
        let mut b = [0; 16];
        b[..4].copy_from_slice(&[self.bytes as u8 * 8, self.depth, self.big as u8, 1]);
        for (i, m) in self.max.iter().enumerate() { b[4 + i * 2..6 + i * 2].copy_from_slice(&m.to_be_bytes()) }
        b[10..13].copy_from_slice(&self.shift);
        b
    }
    fn value(&self, p: u32) -> u32 {
        if self.max == [255; 3] { return (p >> 16 & 255) << self.shift[0] | (p >> 8 & 255) << self.shift[1] | (p & 255) << self.shift[2] }
        [16, 8, 0].iter().zip(self.max).zip(self.shift).map(|((from, max), shift)| ((p >> from & 255) * max as u32 + 127) / 255 << shift).fold(0, |a, b| a | b)
    }
    fn pixel(&self, p: u32, out: &mut Vec<u8>) {
        let v = self.value(p);
        if self.big { out.extend(&v.to_be_bytes()[4 - self.bytes..]) } else { out.extend(&v.to_le_bytes()[..self.bytes]) }
    }
    /// ZRLE leaves out the byte of a pixel that holds no colour: which three to send, if that applies.
    fn short(&self) -> Option<std::ops::Range<usize>> {
        if self.bytes != 4 || self.depth > 24 { return None }
        let used = self.max.iter().zip(self.shift).fold(0u32, |a, (m, s)| a | (*m as u32) << s);
        let low = used >> 24 == 0;
        if !low && used & 255 != 0 { return None }
        Some(if low != self.big { 0..3 } else { 1..4 })
    }
    fn compact(&self, p: u32, short: &Option<std::ops::Range<usize>>, out: &mut Vec<u8>) {
        let Some(r) = short else { return self.pixel(p, out) };
        let v = self.value(p);
        out.extend(&if self.big { v.to_be_bytes() } else { v.to_le_bytes() }[r.clone()]);
    }
}

struct Zip(Box<CompressorOxide>);
impl Zip {
    // Fast, since the network is usually faster than the processor here.
    fn new() -> Self { Zip(Box::new(CompressorOxide::new(create_comp_flags_from_zip_params(2, 15, 0)))) }
    fn pack(&mut self, data: &[u8], out: &mut Vec<u8>) -> io::Result<()> {
        let mut used = 0;
        loop {
            let at = out.len();
            out.resize(at + (data.len() - used) / 2 + 4096, 0);
            let r = deflate(&mut self.0, &data[used..], &mut out[at..], MZFlush::Sync);
            used += r.bytes_consumed;
            out.truncate(at + r.bytes_written);
            match r.status {
                Ok(_) | Err(miniz_oxide::MZError::Buf) if used == data.len() && r.bytes_written < 4096 => return Ok(()),
                Ok(_) => {}
                Err(_) => return Err(bad("compression failed")),
            }
        }
    }
}

/// One tile of up to 64 x 64 pixels, the smallest way that does not take long to find.
fn tile(px: &[u32], w: usize, f: &Format, short: &Option<std::ops::Range<usize>>, out: &mut Vec<u8>) {
    let mut palette = [0u32; 16];
    let mut n = 0;
    for p in px { if !palette[..n].contains(p) { if n == 16 { n = 17; break } palette[n] = *p; n += 1 } }
    match n {
        1 => { out.push(1); f.compact(palette[0], short, out) }
        2..=16 => {
            out.push(n as u8);
            for p in &palette[..n] { f.compact(*p, short, out) }
            let bits = match n { 2 => 1, 3 | 4 => 2, _ => 4 };
            for row in px.chunks_exact(w) {
                let (mut byte, mut have) = (0u8, 0);
                for p in row {
                    byte = byte << bits | palette[..n].iter().position(|q| q == p).unwrap_or(0) as u8;
                    have += bits;
                    if have == 8 { out.push(byte); (byte, have) = (0, 0) }
                }
                if have > 0 { out.push(byte << (8 - have)) }
            }
        }
        _ => { out.push(0); for p in px { f.compact(*p, short, out) } }
    }
}

/// Parts of the picture that changed, as (x, y, w, h): runs of tiles next to each other.
fn changes(old: &[u32], new: &[u32], w: usize, h: usize) -> Vec<(usize, usize, usize, usize)> {
    let mut out: Vec<(usize, usize, usize, usize)> = vec![];
    for y in (0..h).step_by(TILE) {
        let th = TILE.min(h - y);
        let mut open: Option<usize> = None;
        for x in (0..w + TILE).step_by(TILE) {
            let differs = x < w && (y..y + th).any(|r| { let a = r * w + x..r * w + (x + TILE).min(w); old[a.clone()] != new[a] });
            match (open, differs) { (None, true) => open = Some(x), (Some(from), false) => { out.push((from, y, x.min(w) - from, th)); open = None } _ => {} }
        }
    }
    // A strip below another of the same width joins it.
    let mut joined: Vec<(usize, usize, usize, usize)> = vec![];
    for r in out {
        match joined.iter_mut().find(|j| j.0 == r.0 && j.2 == r.2 && j.1 + j.3 == r.1) { Some(j) => j.3 += r.3, None => joined.push(r) }
    }
    joined
}

struct Viewer<'a> {
    s: TcpStream, seat: &'a dyn Seat, f: Format, zip: Zip, zrle: bool, sizes: bool, cursor: bool, cursor_sent: bool,
    /// What the viewer has on its screen.
    seen: Vec<u32>, w: usize, h: usize,
    wants: Option<bool>, version: Option<u32>, last: Instant, down: Vec<u16>, shift: [bool; 2], buttons: u8,
}

/// Tries at the password take turns, and a wrong one makes the next wait.
static GATE: Mutex<()> = Mutex::new(());

/// Serves one viewer until it leaves. `password` must not be empty.
pub fn serve(mut s: TcpStream, seat: &dyn Seat, password: &str) -> io::Result<()> {
    s.set_nodelay(true)?;
    s.set_read_timeout(Some(Duration::from_secs(10)))?;
    s.set_write_timeout(Some(Duration::from_secs(20)))?;
    s.write_all(b"RFB 003.008\n")?;
    let v = take::<12>(&mut s)?;
    let minor = std::str::from_utf8(&v).ok().and_then(|t| t.strip_prefix("RFB 003.")).and_then(|t| t.trim_end().parse::<u32>().ok()).ok_or_else(|| bad("not a VNC viewer"))?;
    if minor < 7 { s.write_all(&2u32.to_be_bytes())? } else {
        s.write_all(&[1, 2])?;
        if take::<1>(&mut s)? != [2] { return Err(bad("the viewer did not choose the password")) }
    }
    let from = s.peer_addr()?.ip().to_canonical();
    let challenge: [u8; 16] = crate::random();
    s.write_all(&challenge)?;
    let answer = take::<16>(&mut s)?;
    let right = {
        let _turn = GATE.lock().unwrap_or_else(|e| e.into_inner());
        let ok = !password.is_empty() && answer.iter().zip(vnc_answer(password, &challenge)).fold(0, |a, (x, y)| a | (x ^ y)) == 0;
        seat.tried(from, ok);
        if !ok { std::thread::sleep(Duration::from_millis(1500)) }
        ok
    };
    if !right {
        s.write_all(&1u32.to_be_bytes())?;
        if minor >= 8 { let t = b"Wrong password"; s.write_all(&(t.len() as u32).to_be_bytes())?; s.write_all(t)? }
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, "wrong password"));
    }
    s.write_all(&0u32.to_be_bytes())?;
    take::<1>(&mut s)?;
    seat.viewer(true);
    let mut v = Viewer { s, seat, f: NATIVE, zip: Zip::new(), zrle: false, sizes: false, cursor: false, cursor_sent: false, seen: vec![], w: 0, h: 0, wants: None, version: None, last: Instant::now(), down: vec![], shift: [false; 2], buttons: 0 };
    let r = v.run();
    // Nothing may stay pressed when a viewer vanishes in the middle of something.
    for k in std::mem::take(&mut v.down) { seat.key(k, false) }
    if v.buttons != 0 { v.click(0) }
    seat.viewer(false);
    r
}

impl Viewer<'_> {
    fn run(&mut self) -> io::Result<()> {
        // The first picture arrives a moment after the desktop learns that somebody is watching.
        let start = Instant::now();
        let mut px = vec![];
        (self.w, self.h) = loop {
            let size = self.seat.picture(&mut px);
            if size.0 > 0 && (self.seat.version() > 0 || start.elapsed() > Duration::from_secs(3)) { break size }
            if start.elapsed() > Duration::from_secs(5) { return Err(bad("there is no picture")) }
            std::thread::sleep(Duration::from_millis(50));
        };
        self.seen = vec![0; self.w * self.h];
        let mut b = vec![];
        b.extend((self.w as u16).to_be_bytes());
        b.extend((self.h as u16).to_be_bytes());
        b.extend(NATIVE.wire());
        b.extend(7u32.to_be_bytes());
        b.extend(b"SigerOS");
        self.s.write_all(&b)?;
        loop {
            let ready = self.wants.is_some_and(|fresh| fresh || self.version != Some(self.seat.version()));
            let pause = if ready { PACE.saturating_sub(self.last.elapsed()) } else if self.wants.is_some() { PACE } else { Duration::from_millis(500) };
            let mut p = libc::pollfd { fd: self.s.as_raw_fd(), events: libc::POLLIN, revents: 0 };
            unsafe { libc::poll(&mut p, 1, pause.as_millis() as i32) };
            if !self.seat.open() { return Ok(()) }
            if p.revents != 0 && !self.message()? { return Ok(()) }
            if ready && self.last.elapsed() >= PACE { self.update(&mut px)? }
        }
    }

    /// False when the viewer has left.
    fn message(&mut self) -> io::Result<bool> {
        let mut kind = [0];
        if self.s.read(&mut kind)? == 0 { return Ok(false) }
        let s = &mut self.s;
        match kind[0] {
            0 => { let b = take::<19>(s)?; self.f = Format::parse(&b[3..])? }
            2 => {
                let n = be16(&take::<3>(s)?[1..]);
                (self.zrle, self.sizes, self.cursor) = (false, false, false);
                for _ in 0..n { match i32::from_be_bytes(take::<4>(s)?) { ZRLE => self.zrle = true, SIZE => self.sizes = true, CURSOR => self.cursor = true, _ => {} } }
            }
            3 => { let b = take::<9>(s)?; self.wants = Some(self.wants == Some(true) || b[0] == 0) }
            4 => { let b = take::<7>(s)?; self.key(u32::from_be_bytes([b[3], b[4], b[5], b[6]]), b[0] != 0) }
            5 => {
                let b = take::<5>(s)?;
                self.seat.pointer(be16(&b[1..]).min(self.w - 1), be16(&b[3..]).min(self.h - 1), b[0] & 7);
                for (bit, up) in [(8, true), (16, false)] { if b[0] & bit != 0 && self.buttons & bit == 0 { self.seat.wheel(up) } }
                self.buttons = b[0];
            }
            6 => {
                let b = take::<7>(s)?;
                let mut left = u32::from_be_bytes([b[3], b[4], b[5], b[6]]) as u64;
                if left > 16 << 20 { return Err(bad("the clipboard is too long")) }
                let mut skip = [0; 4096];
                while left > 0 { let n = left.min(4096) as usize; s.read_exact(&mut skip[..n])?; left -= n as u64 }
            }
            k => return Err(bad(&format!("unknown message {k}"))),
        }
        Ok(true)
    }

    fn click(&mut self, buttons: u8) { self.seat.pointer(usize::MAX, usize::MAX, buttons); self.buttons = buttons }

    fn key(&mut self, symbol: u32, down: bool) {
        let Some((code, shift)) = keys::code(symbol) else { return };
        // The viewer has applied these already.
        if matches!(code, keys::CAPS_LOCK | keys::NUM_LOCK) { return }
        for (i, k) in [keys::LEFT_SHIFT, 54].into_iter().enumerate() { if code == k { self.shift[i] = down } }
        if !down {
            if let Some(i) = self.down.iter().position(|k| *k == code) { self.down.remove(i); self.seat.key(code, false) }
            return;
        }
        // The viewer says which letter it wants, which may need another state of Shift than its keyboard has.
        let held: Vec<u16> = [keys::LEFT_SHIFT, 54].into_iter().zip(self.shift).filter(|k| k.1).map(|k| k.0).collect();
        let wrong = shift.is_some_and(|s| s == held.is_empty());
        if wrong { if held.is_empty() { self.seat.key(keys::LEFT_SHIFT, true) } else { for k in &held { self.seat.key(*k, false) } } }
        self.seat.key(code, true);
        if !self.down.contains(&code) { self.down.push(code) }
        if wrong { if held.is_empty() { self.seat.key(keys::LEFT_SHIFT, false) } else { for k in &held { self.seat.key(*k, true) } } }
    }

    fn update(&mut self, px: &mut Vec<u32>) -> io::Result<()> {
        let version = self.seat.version();
        let (w, h) = self.seat.picture(px);
        if w == 0 || h == 0 { return Ok(()) }
        let mut fresh = self.wants == Some(true);
        let mut parts: Vec<Vec<u8>> = vec![];
        let head = |x: usize, y: usize, w: usize, h: usize, kind: i32| { let mut b = vec![]; for v in [x, y, w, h] { b.extend((v as u16).to_be_bytes()) } b.extend(kind.to_be_bytes()); b };
        if (w, h) != (self.w, self.h) {
            if self.sizes {
                (self.w, self.h) = (w, h);
                self.seen = vec![0; w * h];
                parts.push(head(0, 0, w, h, SIZE));
                fresh = true;
            } else {
                // This viewer cannot change its size: show what fits.
                let mut fit = vec![0xff000000; self.w * self.h];
                for y in 0..h.min(self.h) { let n = w.min(self.w); fit[y * self.w..y * self.w + n].copy_from_slice(&px[y * w..y * w + n]) }
                *px = fit;
            }
        }
        if self.cursor && !self.cursor_sent { self.cursor_sent = true; let mut b = head(1, 1, 0, 0, CURSOR); self.pointer_image(&mut b); parts.push(b) }
        let areas = if fresh { vec![(0, 0, self.w, self.h)] } else { changes(&self.seen, px, self.w, self.h) };
        let short = self.f.short();
        for (x, y, w, h) in areas {
            let mut b = head(x, y, w, h, if self.zrle { ZRLE } else { RAW });
            if self.zrle {
                let (mut raw, mut t) = (vec![], vec![]);
                for ty in (y..y + h).step_by(TILE) {
                    for tx in (x..x + w).step_by(TILE) {
                        let tw = TILE.min(x + w - tx);
                        t.clear();
                        for r in ty..(ty + TILE).min(y + h) { let a = r * self.w + tx; t.extend(&px[a..a + tw]) }
                        tile(&t, tw, &self.f, &short, &mut raw);
                    }
                }
                let at = b.len();
                b.extend([0; 4]);
                self.zip.pack(&raw, &mut b)?;
                let n = (b.len() - at - 4) as u32;
                b[at..at + 4].copy_from_slice(&n.to_be_bytes());
            } else {
                b.reserve(w * h * self.f.bytes);
                for r in y..y + h { let a = r * self.w + x; for p in &px[a..a + w] { self.f.pixel(*p, &mut b) } }
            }
            parts.push(b);
        }
        self.version = Some(version);
        self.last = Instant::now();
        std::mem::swap(&mut self.seen, px);
        if parts.is_empty() { return Ok(()) }
        self.wants = None;
        for (i, part) in parts.chunks(0xffff).enumerate() {
            debug_assert_eq!(i, 0);
            let mut b = vec![0, 0];
            b.extend((part.len() as u16).to_be_bytes());
            for p in part { b.extend(p) }
            self.s.write_all(&b)?;
        }
        Ok(())
    }

    /// Fills in the size of the pointer's picture and adds the picture itself.
    fn pointer_image(&self, b: &mut Vec<u8>) {
        let c: Canvas = desktop::icons::pointer();
        b[4..6].copy_from_slice(&(c.w as u16).to_be_bytes());
        b[6..8].copy_from_slice(&(c.h as u16).to_be_bytes());
        for p in &c.px { self.f.pixel(*p, b) }
        for row in c.px.chunks_exact(c.w as usize) {
            for eight in row.chunks(8) { b.push(eight.iter().enumerate().fold(0, |v, (i, p)| v | ((*p >> 24 > 127) as u8) << (7 - i))) }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use desktop::wire::{Ask, Reason, Start, Tell};
    use std::net::TcpListener;
    use std::os::unix::net::UnixStream;
    use std::sync::atomic::{AtomicU32, Ordering::*};

    struct Fake { px: Mutex<(Vec<u32>, usize, usize)>, version: AtomicU32, log: Mutex<Vec<String>> }
    impl Seat for Fake {
        fn version(&self) -> u32 { self.version.load(SeqCst) }
        fn picture(&self, out: &mut Vec<u32>) -> (usize, usize) { let p = self.px.lock().unwrap(); out.clone_from(&p.0); (p.1, p.2) }
        fn viewer(&self, came: bool) { self.log.lock().unwrap().push(format!("viewer {came}")) }
        fn key(&self, code: u16, down: bool) { self.log.lock().unwrap().push(format!("{code}{}", if down { "+" } else { "-" })) }
        fn pointer(&self, x: usize, y: usize, buttons: u8) { self.log.lock().unwrap().push(format!("at {} {} {buttons}", x as isize, y as isize)) }
        fn wheel(&self, up: bool) { self.log.lock().unwrap().push(format!("wheel {up}")) }
        fn open(&self) -> bool { true }
    }
    /// Smooth areas, flat areas, and small text-like detail.
    fn scene(w: usize, h: usize, seed: u32) -> Vec<u32> {
        (0..w * h).map(|i| { let (x, y) = ((i % w) as u32, (i / w) as u32); 0xff000000 | match (x / 90 + y / 70) % 4 { 0 => 0x336699, 1 => (x * 3 + seed) % 256 << 16 | y % 256, 2 => if (x ^ y) & 1 == 0 { 0xffffff } else { 0 }, _ => (x / 5 * 7 + seed) % 9 * 0x101010 } }).collect()
    }
    fn viewer(port: u16, password: &str) -> (UnixStream, std::thread::JoinHandle<i32>) {
        let (mut ours, theirs) = UnixStream::pair().unwrap();
        let t = std::thread::spawn(move || crate::remote::serve(theirs));
        ours.write_all(&Ask::Start(Start { host: format!("127.0.0.1:{port}"), password: password.into(), ..Default::default() }).encode()).unwrap();
        ours.set_read_timeout(Some(Duration::from_millis(50))).unwrap();
        (ours, t)
    }
    /// Follows the picture until `done` or for five seconds.
    fn follow(s: &mut UnixStream, buf: &mut Vec<u8>, pic: &mut (Vec<u32>, usize, usize), done: impl Fn(&(Vec<u32>, usize, usize)) -> bool) -> Option<Reason> {
        let end = Instant::now() + Duration::from_secs(5);
        while Instant::now() < end && !done(pic) {
            let mut b = vec![0; 1 << 16];
            match s.read(&mut b) { Ok(0) => break, Ok(n) => buf.extend(&b[..n]), Err(_) => continue }
            let mut at = 0;
            while let Some(t) = Tell::next(buf, &mut at).unwrap() {
                match t {
                    Tell::Size(w, h) => *pic = (vec![0; w as usize * h as usize], w as usize, h as usize),
                    Tell::Pixels { x, y, w, h, px } => for r in 0..h as usize { let to = (y as usize + r) * pic.1 + x as usize; pic.0[to..to + w as usize].copy_from_slice(&px[r * w as usize..(r + 1) * w as usize]) },
                    Tell::Failed(why, _) => return Some(why),
                }
            }
            buf.drain(..at);
        }
        None
    }

    #[test]
    fn a_whole_visit() {
        let (w, h) = (333, 211);
        let seat: &'static Fake = Box::leak(Box::new(Fake { px: Mutex::new((scene(w, h, 0), w, h)), version: AtomicU32::new(1), log: Mutex::default() }));
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        std::thread::spawn(move || for s in l.incoming() { let s = s.unwrap(); std::thread::spawn(move || serve(s, seat, "abcd2345")); });
        let (mut bad, _) = viewer(port, "abcd2346");
        assert_eq!(follow(&mut bad, &mut vec![], &mut (vec![], 0, 0), |_| false), Some(Reason::Login));
        assert!(seat.log.lock().unwrap().is_empty());

        let (mut s, t) = viewer(port, "abcd2345");
        let (mut buf, mut pic) = (vec![], (vec![], 0, 0));
        assert_eq!(follow(&mut s, &mut buf, &mut pic, |p| *p == *seat.px.lock().unwrap()), None);
        assert!(pic == *seat.px.lock().unwrap(), "the first picture is wrong");
        for seed in 1..6 {
            // A change, and later a new size.
            let (w, h) = if seed < 4 { (w, h) } else { (w + 100, h - 50) };
            *seat.px.lock().unwrap() = (scene(w, h, seed), w, h);
            seat.version.fetch_add(1, SeqCst);
            follow(&mut s, &mut buf, &mut pic, |p| *p == *seat.px.lock().unwrap());
            assert!(pic == *seat.px.lock().unwrap(), "picture {seed} is wrong");
        }
        for a in [Ask::Key { code: 42, down: true }, Ask::Key { code: 30, down: true }, Ask::Key { code: 30, down: false }, Ask::Key { code: 42, down: false }, Ask::Pointer { x: 5, y: 9000, buttons: 1 }, Ask::Wheel(-1), Ask::Key { code: 31, down: true }] { s.write_all(&a.encode()).unwrap() }
        std::thread::sleep(Duration::from_millis(300));
        drop(s);
        assert_eq!(t.join().unwrap(), 0);
        std::thread::sleep(Duration::from_millis(300));
        let log = seat.log.lock().unwrap().clone();
        // The key that was still down, and the button, are let go when the viewer leaves.
        assert_eq!(log, ["viewer true", "42+", "30+", "30-", "42-", "at 5 160 1", "at 5 160 1", "wheel false", "at 5 160 1", "31+", "31-", "at -1 -1 0", "viewer false"]);
    }

    #[test]
    fn other_pixel_formats() {
        let p = 0xff10e07f;
        let f = |b: [u8; 13]| Format::parse(&[&b[..], &[0; 3]].concat());
        let bytes = |f: Format| { let mut v = vec![]; f.pixel(p, &mut v); v };
        assert_eq!(bytes(NATIVE), [0x7f, 0xe0, 0x10, 0]);
        assert_eq!(NATIVE.short(), Some(0..3));
        assert_eq!(Format::parse(&NATIVE.wire()).unwrap(), NATIVE);
        let rgb565 = f([16, 16, 0, 1, 0, 31, 0, 63, 0, 31, 11, 5, 0]).unwrap();
        assert_eq!(bytes(rgb565), (2u16 << 11 | 55 << 5 | 15).to_le_bytes());
        let big = f([32, 24, 1, 1, 0, 255, 0, 255, 0, 255, 16, 8, 0]).unwrap();
        assert_eq!((bytes(big), big.short()), (vec![0, 0x10, 0xe0, 0x7f], Some(1..4)));
        assert!(f([24, 24, 0, 1, 0, 255, 0, 255, 0, 255, 16, 8, 0]).is_err() && f([8, 8, 0, 0, 0, 7, 0, 7, 0, 3, 0, 3, 6]).is_err());
    }
}
