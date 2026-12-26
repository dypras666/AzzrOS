// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! A window whose contents are drawn by another process. What is said between the two is in `kit::proto`.
use crate::{app::*, gfx::*, lang, programs::Program};
use kit::proto::*;
use std::cell::RefCell;
use std::collections::{HashSet, VecDeque};
use std::fs::File;
use std::io::{ErrorKind, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::{net::UnixStream, process::CommandExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::{Duration, Instant};

pub struct Hosted {
    name: String, child: Option<Child>, sock: UnixStream, file: File,
    /// The last picture received, for a window of its size.
    canvas: Canvas,
    size: (i32, i32), inbox: Inbox, out: VecDeque<u8>, title: Option<String>, menus: Vec<Menu>, unsaved: bool,
    /// A picture is waiting for its turn on the screen.
    pending: bool,
    /// Asked to close, and not heard from since.
    asked: Option<Instant>,
    look: Option<(bool, Color, i32, usize)>, utc_offset: i32, clipboard: String, gone: bool,
}

/// Menu names have to live as long as the desktop, but there are only so many different ones.
fn intern(s: String) -> &'static str {
    thread_local!(static NAMES: RefCell<HashSet<&'static str>> = RefCell::default());
    NAMES.with_borrow_mut(|n| match n.get(s.as_str()) { Some(s) => s, None if n.len() > 5000 => "…", None => { let s: &'static str = s.leak(); n.insert(s); s } })
}

/// A file in memory that has no name.
fn nameless() -> std::io::Result<File> {
    #[cfg(target_os = "linux")] {
        use std::os::fd::FromRawFd;
        let fd = unsafe { libc::memfd_create(c"window".as_ptr(), libc::MFD_CLOEXEC) };
        if fd < 0 { return Err(std::io::Error::last_os_error()) }
        Ok(unsafe { File::from_raw_fd(fd) })
    }
    #[cfg(not(target_os = "linux"))] {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let p = std::env::temp_dir().join(format!("sigeros-window-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        let f = File::options().read(true).write(true).create_new(true).open(&p)?;
        std::fs::remove_file(p)?;
        Ok(f)
    }
}

/// KiB of memory that have to be available before one more program starts: room for that program, and for what is open to go on.
const SPARE: u64 = 64 << 10;

/// Is there too little memory for one more program? Where nobody says how much there is, there is enough.
fn short_of_memory((used, total): (u64, u64)) -> bool { total > 0 && total - used < SPARE }

/// When memory runs out the kernel ends the process that has most of it, counted in thousandths of all memory after adding
/// this number. Without it that is the desktop, which holds a picture of every window, and all of them would close.
/// Only once the program runs: before that it is a copy of the desktop, whose files in /proc belong to root.
#[cfg(target_os = "linux")]
fn goes_before_the_desktop(pid: u32) {
    if let Err(e) = std::fs::write(format!("/proc/{pid}/oom_score_adj"), "500") { eprintln!("desktop: {pid} is not marked as the first to go: {e}") }
}

impl Hosted {
    pub fn start(p: &Program, name: &str, file: Option<&Path>) -> std::io::Result<Self> {
        if short_of_memory(super::monitor::memory()) { return Err(std::io::Error::other(tr("memori hampir habis, tutup beberapa jendela dulu"))) }
        let (sock, theirs) = UnixStream::pair()?;
        sock.set_nonblocking(true)?;
        let pixels = nameless()?;
        let fds = [theirs.as_raw_fd(), pixels.as_raw_fd()];
        let argv = p.command(file);
        let mut c = Command::new(&argv[0]);
        c.args(&argv[1..]).env(ENV, format!("{},{}", fds[0], fds[1])).stdin(std::process::Stdio::null());
        if home().is_dir() { c.current_dir(home()); }
        // These two, and nothing else, are passed on.
        unsafe { c.pre_exec(move || { for fd in fds { if libc::fcntl(fd, libc::F_SETFD, 0) < 0 { return Err(std::io::Error::last_os_error()) } } Ok(()) }) };
        let child = c.spawn()?;
        #[cfg(target_os = "linux")] goes_before_the_desktop(child.id());
        let mut r = Hosted { name: name.into(), child: Some(child), sock, file: pixels, canvas: Canvas::new(1, 1), size: (0, 0), inbox: Inbox::default(), out: VecDeque::new(), title: None, menus: vec![], unsaved: false,
            pending: false, asked: None, look: None, utc_offset: 0, clipboard: String::new(), gone: false };
        r.send(ToProgram::Hello { version: VERSION });
        Ok(r)
    }

    /// Never waits for the program: what it does not take in yet stays in line.
    fn send(&mut self, m: ToProgram) {
        // One that has stopped listening gets no more of what is only of passing interest.
        if self.out.len() > 1 << 16 && matches!(m, ToProgram::Event(Event::Move { .. }) | ToProgram::Tick) { return }
        self.out.extend(m.write());
        self.flush();
    }
    fn flush(&mut self) {
        while !self.out.is_empty() {
            match self.sock.write(self.out.as_slices().0) {
                Ok(n) if n > 0 => { self.out.drain(..n); }
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) if e.kind() == ErrorKind::WouldBlock => return,
                _ => return self.out.clear(), // it is gone; reading will find that out
            }
        }
    }

    fn send_look(&mut self) {
        let t = theme();
        let look = (t.dark, t.accent, self.utc_offset, lang::lang());
        if self.look != Some(look) {
            self.look = Some(look);
            self.send(ToProgram::Look { dark: look.0, accent: look.1, utc_offset: look.2, lang: lang::LANGS[look.3].0.into() });
        }
    }
    /// The program has to know about these before it gets to see what happens next.
    fn sync(&mut self, cx: &mut Cx) {
        self.utc_offset = cx.settings.utc_offset;
        self.send_look();
        if *cx.clipboard != self.clipboard && cx.clipboard.len() < MAX - 8 {
            self.clipboard.clone_from(cx.clipboard);
            self.send(ToProgram::Clipboard(self.clipboard.clone()));
        }
    }

    /// Copy what changed out of the shared file. It is read rather than mapped: a program that
    /// cuts the file short then only spoils its own picture.
    fn fetch(&mut self, r: Rect) -> bool {
        let r = r.intersect(&self.canvas.bounds());
        if r.is_empty() { return false }
        let w = self.canvas.w;
        let rows: Vec<(usize, usize)> = if r.w == w { vec![((r.y * w) as usize, (r.h * w) as usize)] } else { (r.y..r.bottom()).map(|y| ((y * w + r.x) as usize, r.w as usize)).collect() };
        for (at, n) in rows {
            let px = &mut self.canvas.px[at..at + n];
            let mut done = 0;
            while done < n * 4 {
                let got = unsafe { libc::pread(self.file.as_raw_fd(), px.as_mut_ptr().cast::<u8>().add(done).cast(), n * 4 - done, (at * 4 + done) as _) };
                if got <= 0 { break }
                done += got as usize;
            }
            for p in px { *p |= 0xff00_0000 }
        }
        true
    }

    fn receive(&mut self, m: FromProgram, cx: &mut Cx) -> bool {
        self.asked = None;
        match m {
            FromProgram::Frame { w, h, x, y, dw, dh } => {
                if (w, h) != self.size { return false }
                let new = (self.canvas.w, self.canvas.h) != (w, h);
                if new { self.canvas = Canvas::new(w, h) }
                self.fetch(if new { rect(0, 0, w, h) } else { rect(x, y, dw.min(w), dh.min(h)) });
                self.pending = true;
                return true;
            }
            FromProgram::Title(s) => { self.title = Some(s.chars().take(300).collect()); return true }
            FromProgram::Menus(m) => {
                self.menus = m.into_iter().take(12).map(|(n, mut i)| { i.truncate(60); i.retain(|i| i.cmd < 1000); (intern(n), i) }).collect();
                cx.actions.push(Action::MenusChanged);
            }
            FromProgram::Size { w, h } => cx.actions.push(Action::Size(w, h)),
            FromProgram::Toast(s) => cx.toast(s),
            FromProgram::Clipboard(s) => { self.clipboard.clone_from(&s); *cx.clipboard = s }
            FromProgram::Open(p) => {
                let p = PathBuf::from(p);
                match crate::programs::started_by(&p) { Some(k) => cx.actions.push(Action::Open(k, None)), None => cx.actions.push(Action::Open(crate::programs::opener(&p), Some(p))) }
            }
            FromProgram::Close => { self.gone = true; cx.close() }
            FromProgram::Unsaved(b) => self.unsaved = b,
        }
        false
    }

    /// The program ended, or cannot be understood: the window goes, and if it crashed the user is told.
    fn lost(&mut self, cx: &mut Cx) {
        if self.gone { return }
        self.gone = true;
        let mut fine = true;
        if let Some(c) = &mut self.child {
            // The socket closes a moment before the process is quite gone.
            for _ in 0..20 { match c.try_wait() { Ok(Some(s)) => { fine = s.success(); break } _ => std::thread::sleep(Duration::from_millis(5)) } }
        }
        if !fine { cx.toast(trf("{} berhenti tiba-tiba.", &self.name)) }
        cx.close();
    }
}

impl App for Hosted {
    fn title(&self) -> String { self.title.clone().unwrap_or_else(|| self.name.clone()) }
    fn draw(&mut self, c: &mut Canvas) {
        self.send_look();
        c.blit_rounded(&self.canvas, 0, 0, 0);
        if std::mem::take(&mut self.pending) { self.send(ToProgram::Shown) }
    }
    fn event(&mut self, e: Event, cx: &mut Cx) -> bool { self.sync(cx); self.send(ToProgram::Event(e)); false }
    fn menus(&self) -> Vec<Menu> { self.menus.clone() }
    fn command(&mut self, cmd: u32, cx: &mut Cx) -> bool { self.sync(cx); self.send(ToProgram::Command(cmd)); false }
    fn resized(&mut self, w: i32, h: i32) {
        let (w, h) = (w.max(1), h.max(1));
        if (w, h) == self.size { return }
        // Only ever longer: the program may still be drawing at the old size.
        let need = w as u64 * h as u64 * 4;
        if self.file.metadata().map_or(0, |m| m.len()) < need && self.file.set_len(need).is_err() { return }
        self.size = (w, h);
        self.pending = false;
        self.send_look();
        self.send(ToProgram::Resize { w, h });
    }
    fn tick(&mut self) -> bool { self.send(ToProgram::Tick); false }
    fn fd(&self) -> Option<i32> { (!self.gone).then(|| self.sock.as_raw_fd()) }
    fn idle(&mut self, _: &mut Cx) -> bool { self.flush(); false }
    fn busy(&self) -> bool { !self.out.is_empty() && !self.gone && self.asked.is_none() }
    fn readable(&mut self, cx: &mut Cx) -> bool {
        let (mut stale, mut b) = (false, [0; 16384]);
        self.flush();
        // A program that never stops talking must not keep the desktop from its other work.
        for _ in 0..64 {
            match self.sock.read(&mut b) {
                Ok(0) => { self.lost(cx); return stale }
                Ok(n) => self.inbox.push(&b[..n]),
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(_) => { self.lost(cx); return stale }
            }
            loop {
                match self.inbox.next() {
                    Ok(Some(m)) => { stale |= self.receive(m, cx); if self.gone { return stale } }
                    Ok(None) => break,
                    Err(()) => { self.lost(cx); return stale }
                }
            }
        }
        stale
    }
    fn may_close(&mut self) -> bool {
        if !self.unsaved || self.gone { return true }
        // Asked before, and not a word since: it hangs, so the user gets their way.
        if self.asked.is_some_and(|t| t.elapsed() > Duration::from_secs(3)) { return true }
        if self.asked.is_none() { self.send(ToProgram::CloseRequest); self.asked = Some(Instant::now()) }
        false
    }
}

impl Drop for Hosted {
    fn drop(&mut self) {
        let _ = self.sock.shutdown(std::net::Shutdown::Both);
        // It ends by itself now; one that does not is made to.
        let Some(mut c) = self.child.take() else { return };
        let _ = std::thread::Builder::new().spawn(move || {
            for _ in 0..50 { if !matches!(c.try_wait(), Ok(None)) { return } std::thread::sleep(Duration::from_millis(100)) }
            let _ = c.kill();
            let _ = c.wait();
        });
    }
}

#[cfg(test)]
mod tests {
    #[test] fn one_more_program_needs_memory() {
        assert!(super::short_of_memory((2_000_000 - 60_000, 2_000_000)));
        assert!(!super::short_of_memory((2_000_000 - 70_000, 2_000_000)));
        assert!(!super::short_of_memory((0, 0)));
    }
}
