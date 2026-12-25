// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! A window onto the screen of another computer. A program of its own does the talking; see `wire`.
use crate::{app::*, gfx::*, known, wire::*};
use std::collections::HashSet;
use std::io::{ErrorKind, Read, Write};
use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::net::UnixStream;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const MOST_PIXELS: i64 = 32 << 20;
const DELETE: [u16; 3] = [29, 56, 111]; // Ctrl, Alt, Delete

pub struct Remote {
    start: Start, link: Option<UnixStream>, begun: bool, input: Vec<u8>, output: Vec<u8>,
    /// Where the pointer went while the other side was busy; only the last place matters.
    moved: Option<Ask>,
    at: (u16, u16), buttons: u8, held: HashSet<u16>, screen: Option<Canvas>, failed: Option<(Reason, String)>, w: i32, h: i32,
}

impl Remote {
    pub fn new(start: Start) -> Self {
        Remote { start, link: None, begun: false, input: vec![], output: vec![], moved: None, at: (0, 0), buttons: 0, held: HashSet::new(), screen: None, failed: None, w: 0, h: 0 }
    }
    /// For tests: talk to whoever has the other end.
    pub fn with_link(start: Start, link: UnixStream) -> Self {
        let mut r = Self::new(start);
        r.begin(link);
        r
    }
    fn begin(&mut self, link: UnixStream) {
        let _ = link.set_nonblocking(true);
        self.link = Some(link);
        self.begun = true;
        self.failed = None;
        self.input.clear();
        self.output = Ask::Start(self.start.clone()).encode();
        (self.moved, self.buttons) = (None, 0);
        self.held.clear();
        self.flush();
    }
    fn connect(&mut self) {
        // Windows takes the size asked for. Below this its own dialogs no longer fit.
        (self.start.w, self.start.h) = ((self.w.clamp(800, 8192) & !1) as u16, self.h.clamp(600, 8192) as u16);
        self.start.known_hosts = known::file();
        self.screen = None;
        let run = || {
            let (ours, theirs) = UnixStream::pair()?;
            let mut p = Command::new(std::env::var_os("AMR_REMOTE").unwrap_or_else(|| "/bin/remote".into())).stdin(OwnedFd::from(theirs)).stdout(Stdio::null()).spawn()?;
            std::thread::spawn(move || p.wait());
            Ok::<_, std::io::Error>(ours)
        };
        match run() { Ok(l) => self.begin(l), Err(e) => { self.begun = true; self.link = None; self.failed = Some((Reason::Other, e.to_string())) } }
    }
    fn alive(&self) -> bool { self.link.is_some() && self.failed.is_none() }
    fn ask(&mut self, a: Ask) {
        if !self.alive() || self.screen.is_none() { return }
        if matches!(a, Ask::Pointer { .. }) && !self.output.is_empty() && self.moved.as_ref().is_none_or(|m| matches!((m, &a), (Ask::Pointer { buttons: x, .. }, Ask::Pointer { buttons: y, .. }) if x == y)) { self.moved = Some(a) }
        else {
            if let Some(m) = self.moved.take() { self.output.extend(m.encode()) }
            self.output.extend(a.encode());
        }
        self.flush();
    }
    fn flush(&mut self) {
        let Some(l) = &mut self.link else { return };
        loop {
            if self.output.is_empty() { match self.moved.take() { Some(m) => self.output = m.encode(), None => return } }
            match l.write(&self.output) {
                Ok(n) if n > 0 => { self.output.drain(..n); }
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                // If it is full, there will be another chance. If it is broken, reading says so.
                _ => return,
            }
        }
    }
    fn receive(&mut self) -> bool {
        let mut changed = false;
        let until = Instant::now() + Duration::from_millis(12);
        let mut b = vec![0; 256 << 10];
        while let Some(l) = &mut self.link {
            let ended = match l.read(&mut b) {
                Ok(n) if n > 0 => { self.input.extend_from_slice(&b[..n]); false }
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                _ => true,
            };
            let mut at = 0;
            let broken = loop { match Tell::next(&self.input, &mut at) { Ok(Some(t)) => { self.told(t); changed = true } Ok(None) => break false, Err(()) => break true } };
            self.input.drain(..at);
            if ended || broken {
                self.link = None;
                if self.failed.is_none() { self.failed = Some((Reason::Ended, String::new())) }
                return true;
            }
            if Instant::now() > until { break }
        }
        changed
    }
    fn told(&mut self, t: Tell) {
        match t {
            Tell::Size(w, h) => { let (w, h) = (w as i32, h as i32); self.screen = (w > 0 && h > 0 && w as i64 * h as i64 <= MOST_PIXELS).then(|| Canvas::new(w, h)) }
            Tell::Pixels { x, y, w, h, px } => {
                let (x, y, w, h) = (x as usize, y as usize, w as usize, h as usize);
                let Some(s) = &mut self.screen else { return };
                let sw = s.w as usize;
                if w == 0 || x + w > sw || y + h > s.h as usize { return }
                for (i, row) in px.chunks_exact(w).enumerate() { let to = (y + i) * sw + x; s.px[to..to + w].copy_from_slice(row) }
            }
            Tell::Failed(r, s) => self.failed = Some((r, s)),
        }
    }
    fn size(&self) -> (i32, i32) { self.screen.as_ref().map_or((1, 1), |s| (s.w, s.h)) }
    /// Where the picture is: whole, in the middle, and never larger than it is.
    fn view(&self) -> Rect {
        let (sw, sh) = self.size();
        let (w, h) = if sw <= self.w && sh <= self.h { (sw, sh) } else if self.w as i64 * sh as i64 <= self.h as i64 * sw as i64 { (self.w, (self.w as i64 * sh as i64 / sw as i64) as i32) } else { ((self.h as i64 * sw as i64 / sh as i64) as i32, self.h) };
        rect((self.w - w) / 2, (self.h - h) / 2, w.max(1), h.max(1))
    }
    fn point(&mut self, x: i32, y: i32) {
        let (v, (sw, sh)) = (self.view(), self.size());
        let to = |p: i32, len: i32, size: i32| (p.clamp(0, len - 1) as i64 * size as i64 / len as i64) as u16;
        self.at = (to(x - v.x, v.w, sw), to(y - v.y, v.h, sh));
        self.ask(Ask::Pointer { x: self.at.0, y: self.at.1, buttons: self.buttons });
    }
    fn message(&self) -> String {
        match &self.failed {
            None => trf("Menghubungi {}…", &self.start.host),
            Some((Reason::Unreachable, _)) => trf("{} tidak bisa dihubungi. Pastikan menyala dan izin akses jarak jauhnya aktif.", &self.start.host),
            Some((Reason::Login, _)) => tr("Nama pengguna atau kata sandi ditolak.").into(),
            Some((Reason::Unsupported, _)) => trf("{} meminta cara masuk yang belum didukung.", &self.start.host),
            Some((Reason::NewIdentity, _)) => trf("Identitas {} berbeda dari sebelumnya. Lanjutkan hanya bila Anda tahu sebabnya.", &self.start.host),
            Some((Reason::Ended, _)) => tr("Sambungan terputus.").into(),
            Some((Reason::Other, s)) => trf("Gagal: {}", s),
        }
    }
    fn again(&self) -> (Rect, &'static str) {
        let s = if matches!(self.failed, Some((Reason::NewIdentity, _))) { tr("Percayai dan Sambungkan") } else { tr("Coba Lagi") };
        let w = text_width(Face::Ui, 13.0, s) + 32;
        (rect((self.w - w) / 2, self.h / 2 + 34, w, 34), s)
    }
    fn retry(&mut self) {
        if matches!(self.failed, Some((Reason::NewIdentity, _))) { let _ = known::forget(&known::file(), &self.start.host); }
        self.connect();
    }
}

impl App for Remote {
    fn title(&self) -> String { self.start.host.clone() }
    fn menus(&self) -> Vec<Menu> { vec![(tr("Sambungan"), vec![item(tr("Kirim Ctrl+Alt+Del"), None, 1), item(tr("Sambungkan Ulang"), None, 2)])] }
    fn command(&mut self, cmd: u32, _cx: &mut Cx) -> bool {
        match cmd {
            1 => for down in [true, false] { for code in DELETE { self.ask(Ask::Key { code, down }) } },
            _ => self.connect(),
        }
        true
    }
    fn draw(&mut self, c: &mut Canvas) {
        let t = theme();
        if let (Some(s), None) = (&self.screen, &self.failed) {
            c.fill(c.bounds(), 0xff16171a);
            let v = self.view();
            return if (v.w, v.h) == (s.w, s.h) { c.blit_rounded(s, v.x, v.y, 0) } else { c.blit_scaled(s, v, 256) };
        }
        let (a, b) = two_lines(Face::Ui, 14.0, &self.message(), (c.w - 60).min(460));
        for (i, s) in [a, b].iter().enumerate() { c.text_center(rect(20, c.h / 2 - 44 + i as i32 * 24, c.w - 40, 24), Face::Ui, 14.0, if self.failed.is_some() { t.text } else { t.dim }, s) }
        if self.failed.is_some() { let (r, s) = self.again(); button(c, r, s, true) }
    }
    fn event(&mut self, e: Event, _cx: &mut Cx) -> bool {
        if self.failed.is_some() {
            return match e { Event::Down { x, y, .. } if self.again().0.contains(x, y) => { self.retry(); true } Event::Key { key: Key::Enter, .. } if !matches!(self.failed, Some((Reason::NewIdentity, _))) => { self.retry(); true } _ => false };
        }
        match e {
            Event::Down { x, y, right, .. } => { self.buttons |= if right { 4 } else { 1 }; self.point(x, y) }
            Event::Up { x, y } => { self.buttons = 0; self.point(x, y) }
            Event::Move { x, y, .. } => self.point(x, y),
            Event::Wheel { dy, .. } => self.ask(Ask::Wheel(dy.clamp(-10, 10) as i8)),
            _ => {}
        }
        false
    }
    fn raw_key(&mut self, code: u16, down: bool) -> bool {
        if !self.alive() || self.screen.is_none() { return false }
        if down { self.held.insert(code); } else if !self.held.remove(&code) { return false }
        self.ask(Ask::Key { code, down });
        true
    }
    fn resized(&mut self, w: i32, h: i32) { (self.w, self.h) = (w, h); if !self.begun { self.connect() } }
    fn tick(&mut self) -> bool { self.flush(); false }
    fn fd(&self) -> Option<i32> { self.link.as_ref().map(|l| l.as_raw_fd()) }
    fn readable(&mut self, _cx: &mut Cx) -> bool { let r = self.receive(); self.flush(); r }
}
