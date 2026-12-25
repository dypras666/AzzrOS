// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! The program's side of [`proto`]: implement [`Program`] and hand it to [`run`].
//! [`Connection`] is there for programs that would rather write their pixels themselves.
use crate::{gfx::Canvas, lang, proto::*, ui::*};
use std::io::{self, ErrorKind, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::net::UnixStream;
use std::path::Path;

pub type Menu = (&'static str, Vec<MenuItem>);

/// What a program may ask of the desktop while it handles something.
#[derive(Default)]
pub struct Cx { clipboard: String, asks: Vec<FromProgram> }

impl Cx {
    pub fn toast(&mut self, s: impl Into<String>) { self.asks.push(FromProgram::Toast(s.into())) }
    pub fn close(&mut self) { self.asks.push(FromProgram::Close) }
    /// Open a file or folder with the program that is meant for it, or start a program by its `.desktop` file.
    pub fn open(&mut self, p: &Path) { self.asks.push(FromProgram::Open(p.to_string_lossy().into_owned())) }
    pub fn resize(&mut self, w: i32, h: i32) { self.asks.push(FromProgram::Size { w, h }) }
    pub fn clipboard(&self) -> &str { &self.clipboard }
    pub fn copy(&mut self, s: impl Into<String>) {
        self.clipboard = s.into();
        // Anything longer could not be sent; it can still be pasted within this program.
        if self.clipboard.len() < MAX - 8 { self.asks.push(FromProgram::Clipboard(self.clipboard.clone())) }
    }
}

/// A program with a window. Every function that returns a `bool` says with it whether to draw again.
pub trait Program {
    fn title(&self) -> String;
    /// Draw the whole window. What has not changed since the last time is found out and not sent.
    fn draw(&mut self, c: &mut Canvas);
    fn event(&mut self, e: Event, cx: &mut Cx) -> bool;
    fn menus(&self) -> Vec<Menu> { Vec::new() }
    fn command(&mut self, _cmd: u32, _cx: &mut Cx) -> bool { false }
    fn resized(&mut self, _w: i32, _h: i32) {}
    /// About once a second.
    fn tick(&mut self, _cx: &mut Cx) -> bool { false }
    /// While this is so, closing the window asks `may_close` first.
    fn unsaved(&self) -> bool { false }
    /// True closes the window; otherwise ask the user, and call `Cx::close` when they agree.
    fn may_close(&mut self, _cx: &mut Cx) -> bool { true }
    /// Something slow is waiting to be done; `work` is called once the window shows that.
    fn has_work(&self) -> bool { false }
    fn work(&mut self, _cx: &mut Cx) -> bool { false }
    /// The desktop is gone, and this process ends next: the last chance to keep unsaved work.
    fn abandoned(&mut self) {}
}

/// The two things the desktop hands to a program.
pub struct Connection { sock: UnixStream, file: OwnedFd, inbox: Inbox, map: Option<(*mut u32, usize)> }

impl Connection {
    /// `None` when the program was not started by the desktop.
    pub fn from_env() -> Option<Self> {
        let v = std::env::var(ENV).ok()?;
        std::env::remove_var(ENV);
        let (a, b) = v.split_once(',')?;
        let (a, b) = (a.parse::<i32>().ok()?, b.parse::<i32>().ok()?);
        for fd in [a, b] {
            // Programs started from here must not inherit them.
            if fd < 3 || unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) } != 0 { return None }
        }
        let c = unsafe { Connection { sock: UnixStream::from_raw_fd(a), file: OwnedFd::from_raw_fd(b), inbox: Inbox::default(), map: None } };
        c.sock.set_nonblocking(true).ok()?;
        Some(c)
    }
    pub fn fd(&self) -> i32 { self.sock.as_raw_fd() }

    /// Sends all of it, waiting if need be. An error means the desktop is gone.
    pub fn send(&mut self, m: &FromProgram) -> io::Result<()> {
        self.send_bytes(&m.write())
    }
    fn send_bytes(&mut self, b: &[u8]) -> io::Result<()> {
        let mut at = 0;
        while at < b.len() {
            match self.sock.write(&b[at..]) {
                Ok(n) => at += n,
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) if e.kind() == ErrorKind::WouldBlock => { wait(self.fd(), libc::POLLOUT, -1); }
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    /// The next message if one arrives within `ms` milliseconds, where -1 is for ever.
    pub fn next(&mut self, ms: i32) -> io::Result<Option<ToProgram>> {
        let lost = || io::Error::from(ErrorKind::ConnectionAborted);
        let mut waited = false;
        loop {
            if let Some(m) = self.inbox.next().map_err(|_| lost())? { return Ok(Some(m)) }
            let mut b = [0; 16384];
            match self.sock.read(&mut b) {
                Ok(0) => return Err(lost()),
                Ok(n) => self.inbox.push(&b[..n]),
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) if e.kind() == ErrorKind::WouldBlock => {
                    if waited || ms == 0 { return Ok(None) }
                    waited = wait(self.fd(), libc::POLLIN, ms) || ms > 0;
                }
                Err(e) => return Err(e),
            }
        }
    }

    /// The picture for a window of this size, as announced by `Resize`.
    pub fn pixels(&mut self, w: i32, h: i32) -> io::Result<&mut [u32]> {
        let n = w.max(1) as usize * h.max(1) as usize;
        if self.map.is_none_or(|m| m.1 < n) {
            self.unmap();
            let mut st: libc::stat = unsafe { std::mem::zeroed() };
            // Touching memory past the end of the file would kill this process.
            if unsafe { libc::fstat(self.file.as_raw_fd(), &mut st) } != 0 || (st.st_size as usize) < n * 4 { return Err(io::Error::other("the picture is smaller than the window")) }
            let p = unsafe { libc::mmap(std::ptr::null_mut(), n * 4, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_SHARED, self.file.as_raw_fd(), 0) };
            if p == libc::MAP_FAILED { return Err(io::Error::last_os_error()) }
            self.map = Some((p.cast(), n));
        }
        let Some((p, _)) = self.map else { unreachable!() };
        Ok(unsafe { std::slice::from_raw_parts_mut(p, n) })
    }
    fn unmap(&mut self) { if let Some((p, n)) = self.map.take() { unsafe { libc::munmap(p.cast(), n * 4); } } }
}
impl Drop for Connection { fn drop(&mut self) { self.unmap() } }

fn wait(fd: i32, events: i16, ms: i32) -> bool {
    let mut p = libc::pollfd { fd, events, revents: 0 };
    unsafe { libc::poll(&mut p, 1, ms) > 0 }
}

/// Apply what the desktop says about colours and language. Returns the hours from UTC.
pub fn look(dark: bool, accent: u32, utc_offset: i32, l: &str) -> i32 {
    set_theme(Theme::new(dark, accent));
    lang::set_lang(lang::LANGS.iter().position(|x| x.0 == l).unwrap_or(1));
    set_utc_offset(utc_offset);
    utc_offset
}

/// Show a window and look after it until it closes. `make` is called once size, colours and language are known.
/// Returns the exit code for the process.
pub fn run<P: Program>(make: impl FnOnce(&mut Cx) -> P) -> i32 {
    let Some(mut c) = Connection::from_env() else { eprintln!("this program has a window, so it can only be started by the SigerOS desktop"); return 1 };
    let (mut size, mut looked) = ((0, 0), false);
    while size.0 == 0 || !looked {
        match c.next(-1) {
            Ok(Some(ToProgram::Resize { w, h })) => size = (w, h),
            Ok(Some(ToProgram::Look { dark, accent, utc_offset, lang })) => { look(dark, accent, utc_offset, &lang); looked = true }
            Ok(_) => {}
            Err(_) => return 1,
        }
    }
    let mut cx = Cx::default();
    let mut p = make(&mut cx);
    p.resized(size.0, size.1);
    if serve(&mut c, &mut p, &mut cx, size).is_err() { p.abandoned() }
    0
}

fn serve<P: Program>(c: &mut Connection, p: &mut P, cx: &mut Cx, mut size: (i32, i32)) -> io::Result<()> {
    let (mut stale, mut whole, mut shown) = (true, true, true);
    let (mut title, mut menus, mut unsaved) = (String::new(), vec![], false);
    let mut canvas = Canvas::new(size.0, size.1);
    let mut later: Option<ToProgram> = None;
    loop {
        // Everything that has arrived is dealt with before drawing once.
        let mut ms = if shown && (stale || p.has_work()) { 0 } else { -1 };
        loop {
            let m = match later.take() { Some(m) => m, None => match c.next(ms)? { Some(m) => m, None => break } };
            ms = 0;
            stale |= match m {
                ToProgram::Event(e) => {
                    // Of a row of movements only the last matters.
                    if matches!(e, Event::Move { .. }) { later = c.next(0)?; if matches!(later, Some(ToProgram::Event(Event::Move { .. }))) { continue } }
                    p.event(e, cx)
                }
                ToProgram::Command(n) => p.command(n, cx),
                ToProgram::Tick => p.tick(cx),
                ToProgram::Resize { w, h } => { size = (w, h); (whole, shown) = (true, true); p.resized(w, h); true }
                ToProgram::Look { dark, accent, utc_offset, lang } => { look(dark, accent, utc_offset, &lang); true }
                ToProgram::Clipboard(s) => { cx.clipboard = s; false }
                ToProgram::CloseRequest => { if p.may_close(cx) { cx.close() } true }
                ToProgram::Shown => { shown = true; false }
                ToProgram::Hello { .. } => false,
            };
            // What was asked for goes out in the order it happened.
            for a in std::mem::take(&mut cx.asks) { c.send(&a)?; if a == FromProgram::Close { return Ok(()) } }
        }
        // Known before the window can be closed, even while nothing is drawn.
        if p.unsaved() != unsaved { unsaved = !unsaved; c.send(&FromProgram::Unsaved(unsaved))? }
        if stale && shown {
            stale = false;
            let t = p.title();
            if t != title { c.send(&FromProgram::Title(t.clone()))?; title = t }
            let m = FromProgram::Menus(p.menus().into_iter().map(|(n, i)| (n.to_string(), i)).collect()).write();
            if m != menus { c.send_bytes(&m)?; menus = m }
            if (canvas.w, canvas.h) != (size.0.max(1), size.1.max(1)) { canvas = Canvas::new(size.0, size.1) }
            let all = canvas.bounds();
            canvas.set_clip(all);
            canvas.fill(all, theme().bg);
            p.draw(&mut canvas);
            let px = c.pixels(size.0, size.1)?;
            let w = canvas.w as usize;
            let (mut top, mut bottom) = (usize::MAX, 0);
            for (y, (new, old)) in canvas.px.chunks_exact(w).zip(px.chunks_exact_mut(w)).enumerate() {
                if whole || new != old { old.copy_from_slice(new); top = top.min(y); bottom = y + 1 }
            }
            if top < bottom {
                c.send(&FromProgram::Frame { w: size.0, h: size.1, x: 0, y: top as i32, dw: size.0, dh: (bottom - top) as i32 })?;
                (whole, shown) = (false, false);
            }
        } else if shown && p.has_work() {
            stale |= p.work(cx);
            for a in std::mem::take(&mut cx.asks) { c.send(&a)?; if a == FromProgram::Close { return Ok(()) } }
        }
    }
}
