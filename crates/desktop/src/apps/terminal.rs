// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

use crate::{app::*, gfx::*};
use std::collections::VecDeque;
use std::io;

const SIZE: f32 = 13.5;
const PAD: i32 = 8;
const HISTORY: usize = 3000;

#[derive(Clone, Copy, PartialEq)]
pub struct Cell { pub ch: char, fg: Color, bg: Color, bold: bool }
const DEF: Color = 0; // "default colour" marker

pub struct Screen {
    pub cols: usize, pub rows: usize, pub grid: Vec<Vec<Cell>>, history: VecDeque<Vec<Cell>>, pub x: usize, pub y: usize, saved: (usize, usize),
    pen: Cell, inverse: bool, top: usize, bottom: usize, alt: Option<Vec<Vec<Cell>>>, wrap: bool, show_cursor: bool, app_keys: bool, paste: bool, reply: Vec<u8>, title: Option<String>,
}

const BLANK: Cell = Cell { ch: ' ', fg: DEF, bg: DEF, bold: false };
const ANSI: [Color; 16] = [0xff2a2d37, 0xffe5636a, 0xff62c98a, 0xffe3b45c, 0xff6d9bf0, 0xffc583dd, 0xff5cc3cf, 0xffd5d8df, 0xff6b7080, 0xfff58a8f, 0xff8fe0ad, 0xfff4cf85, 0xff96b9fa, 0xffdaa6ec, 0xff8bdde6, 0xffffffff];

fn indexed(n: u16) -> Color {
    match n {
        0..=15 => ANSI[n as usize],
        16..=231 => { let n = n as u32 - 16; let f = |v: u32| if v == 0 { 0 } else { 55 + v * 40 }; 0xff00_0000 | f(n / 36) << 16 | f(n / 6 % 6) << 8 | f(n % 6) }
        _ => { let v = 8 + (n.min(255) as u32 - 232) * 10; 0xff00_0000 | v << 16 | v << 8 | v }
    }
}

impl Screen {
    pub fn new(cols: usize, rows: usize) -> Self {
        Screen { cols, rows, grid: vec![vec![BLANK; cols]; rows], history: VecDeque::new(), x: 0, y: 0, saved: (0, 0), pen: BLANK, inverse: false, top: 0, bottom: rows - 1, alt: None, wrap: false,
                 show_cursor: true, app_keys: false, paste: false, reply: vec![], title: None }
    }
    pub fn resize(&mut self, cols: usize, rows: usize) {
        if (cols, rows) == (self.cols, self.rows) { return }
        // Keep the cursor's line on screen by pushing lines off the top.
        while self.y >= rows { let l = self.grid.remove(0); if self.alt.is_none() { self.remember(l) } self.y -= 1 }
        for g in std::iter::once(&mut self.grid).chain(self.alt.as_mut()) {
            g.resize(rows, vec![]);
            for l in g { l.resize(cols, BLANK) }
        }
        self.cols = cols; self.rows = rows; self.top = 0; self.bottom = rows - 1;
        self.x = self.x.min(cols - 1);
        self.wrap = false;
    }
    fn remember(&mut self, l: Vec<Cell>) { self.history.push_back(l); if self.history.len() > HISTORY { self.history.pop_front(); } }
    fn blank(&self) -> Cell { Cell { bg: self.pen.bg, ..BLANK } }
    /// `keep`: lines leaving the top go to the history.
    fn scroll_up(&mut self, n: usize, keep: bool) {
        for _ in 0..n.min(self.rows) {
            let l = self.grid.remove(self.top);
            if keep && self.top == 0 && self.alt.is_none() { self.remember(l) }
            self.grid.insert(self.bottom, vec![self.blank(); self.cols]);
        }
    }
    fn scroll_down(&mut self, n: usize) { for _ in 0..n.min(self.rows) { self.grid.remove(self.bottom); self.grid.insert(self.top, vec![self.blank(); self.cols]) } }
    fn newline(&mut self) { if self.y == self.bottom { self.scroll_up(1, true) } else if self.y + 1 < self.rows { self.y += 1 } }
    fn sgr(&mut self, p: &[Vec<u16>]) {
        let mut i = 0;
        if p.is_empty() { self.pen = BLANK; self.inverse = false }
        while i < p.len() {
            let n = p[i].first().copied().unwrap_or(0);
            match n {
                0 => { self.pen = BLANK; self.inverse = false } 1 => self.pen.bold = true, 22 => self.pen.bold = false, 7 => self.inverse = true, 27 => self.inverse = false,
                30..=37 => self.pen.fg = ANSI[n as usize - 30], 90..=97 => self.pen.fg = ANSI[n as usize - 82], 39 => self.pen.fg = DEF,
                40..=47 => self.pen.bg = ANSI[n as usize - 40], 100..=107 => self.pen.bg = ANSI[n as usize - 92], 49 => self.pen.bg = DEF,
                38 | 48 => {
                    // Both "38;5;n" and "38:5:n" are in use.
                    let own = p[i].len() > 1;
                    let a: Vec<u16> = if own { p[i][1..].to_vec() } else { p[i + 1..].iter().map(|v| v.first().copied().unwrap_or(0)).collect() };
                    let (c, used) = match a.as_slice() {
                        [5, n, ..] => (Some(indexed(*n)), 2),
                        [2, r, g, b, ..] => (Some(0xff00_0000 | (*r as u32 & 255) << 16 | (*g as u32 & 255) << 8 | *b as u32 & 255), 4),
                        _ => (None, 0),
                    };
                    if let Some(c) = c { if n == 38 { self.pen.fg = c } else { self.pen.bg = c } }
                    if !own { i += used }
                }
                _ => {}
            }
            i += 1;
        }
    }
    fn alternate(&mut self, on: bool) {
        self.wrap = false;
        if on && self.alt.is_none() { self.saved = (self.x, self.y); self.alt = Some(std::mem::replace(&mut self.grid, vec![vec![BLANK; self.cols]; self.rows])) }
        else if !on { if let Some(g) = self.alt.take() { self.grid = g; (self.x, self.y) = (self.saved.0.min(self.cols - 1), self.saved.1.min(self.rows - 1)) } }
    }
    pub fn text(&self) -> String { self.grid.iter().map(|l| l.iter().map(|c| c.ch).collect::<String>().trim_end().to_string()).collect::<Vec<_>>().join("\n") }
}

impl vte::Perform for Screen {
    fn print(&mut self, ch: char) {
        if self.wrap { self.wrap = false; self.x = 0; self.newline() }
        let mut c = Cell { ch, ..self.pen };
        if self.inverse { c.fg = if self.pen.bg == DEF { 0xff1b1e27 } else { self.pen.bg }; c.bg = if self.pen.fg == DEF { 0xffd5d8df } else { self.pen.fg } }
        self.grid[self.y][self.x] = c;
        if self.x + 1 < self.cols { self.x += 1 } else { self.wrap = true }
    }
    fn execute(&mut self, b: u8) {
        self.wrap = false;
        match b { 8 => self.x = self.x.saturating_sub(1), 9 => self.x = ((self.x / 8 + 1) * 8).min(self.cols - 1), 10..=12 => self.newline(), 13 => self.x = 0, _ => {} }
    }
    fn osc_dispatch(&mut self, p: &[&[u8]], _: bool) { if let [b"0" | b"2", t, ..] = p { self.title = Some(String::from_utf8_lossy(t).chars().filter(|c| !c.is_control()).take(80).collect()) } }
    fn esc_dispatch(&mut self, i: &[u8], _: bool, b: u8) {
        if !i.is_empty() { return }
        match b {
            b'7' => self.saved = (self.x, self.y),
            b'8' => (self.x, self.y) = (self.saved.0.min(self.cols - 1), self.saved.1.min(self.rows - 1)),
            b'D' => self.newline(), b'E' => { self.x = 0; self.newline() }
            b'M' => if self.y == self.top { self.scroll_down(1) } else { self.y = self.y.saturating_sub(1) },
            b'c' => *self = Screen::new(self.cols, self.rows),
            _ => {}
        }
        self.wrap = false;
    }
    fn csi_dispatch(&mut self, params: &vte::Params, inter: &[u8], _: bool, act: char) {
        let p: Vec<Vec<u16>> = params.iter().map(|s| s.to_vec()).collect();
        let raw = |i: usize| p.get(i).and_then(|v| v.first()).copied().unwrap_or(0) as usize;
        let n = raw(0).max(1);
        let (cols, rows, blank) = (self.cols, self.rows, self.blank());
        if inter == b"?" {
            if act == 'h' || act == 'l' {
                let on = act == 'h';
                for v in p.iter().filter_map(|v| v.first()) { match v { 1 => self.app_keys = on, 25 => self.show_cursor = on, 47 | 1047 | 1049 => self.alternate(on), 2004 => self.paste = on, _ => {} } }
            }
            return;
        }
        if !inter.is_empty() { return }
        if act != 'm' { self.wrap = false }
        match act {
            'A' => self.y = self.y.saturating_sub(n), 'B' | 'e' => self.y = (self.y + n).min(rows - 1), 'C' | 'a' => self.x = (self.x + n).min(cols - 1), 'D' => self.x = self.x.saturating_sub(n),
            'E' => { self.x = 0; self.y = (self.y + n).min(rows - 1) } 'F' => { self.x = 0; self.y = self.y.saturating_sub(n) }
            'G' | '`' => self.x = (n - 1).min(cols - 1), 'd' => self.y = (n - 1).min(rows - 1),
            'H' | 'f' => { self.y = (n - 1).min(rows - 1); self.x = (raw(1).max(1) - 1).min(cols - 1) }
            'J' => {
                let (a, b) = match raw(0) { 0 => { self.grid[self.y][self.x..].fill(blank); (self.y + 1, rows) } 1 => { self.grid[self.y][..=self.x].fill(blank); (0, self.y) } 3 => { self.history.clear(); (0, 0) } _ => (0, rows) };
                for l in &mut self.grid[a..b] { l.fill(blank) }
            }
            'K' => { let r = match raw(0) { 0 => self.x..cols, 1 => 0..self.x + 1, _ => 0..cols }; self.grid[self.y][r].fill(blank) }
            'L' | 'M' if self.y >= self.top && self.y <= self.bottom => {
                let top = std::mem::replace(&mut self.top, self.y);
                if act == 'L' { self.scroll_down(n) } else { self.scroll_up(n, false) }
                self.top = top;
            }
            'P' => { let l = &mut self.grid[self.y]; let n = n.min(cols - self.x); l.drain(self.x..self.x + n); l.resize(cols, blank) }
            '@' => { let l = &mut self.grid[self.y]; for _ in 0..n.min(cols) { l.insert(self.x, blank) } l.truncate(cols) }
            'X' => { let e = (self.x + n).min(cols); self.grid[self.y][self.x..e].fill(blank) }
            'S' => self.scroll_up(n, true), 'T' => self.scroll_down(n),
            'r' => { let b = if raw(1) == 0 { rows } else { raw(1).min(rows) }; if n < b { self.top = n - 1; self.bottom = b - 1; self.x = 0; self.y = 0 } }
            's' => self.saved = (self.x, self.y), 'u' => (self.x, self.y) = (self.saved.0.min(cols - 1), self.saved.1.min(rows - 1)),
            'm' => self.sgr(&p),
            'n' if raw(0) == 6 => { let s = format!("\x1b[{};{}R", self.y + 1, self.x + 1); self.reply.extend(s.bytes()) }
            'c' => self.reply.extend(b"\x1b[?6c"),
            _ => {}
        }
    }
}

pub struct Terminal { scr: Screen, parser: vte::Parser, fd: i32, pid: i32, back: usize, sel: Option<((usize, usize), (usize, usize))>, out: Vec<u8> }

impl Terminal {
    pub fn new() -> io::Result<Self> {
        let shell = c"/bin/sh";
        let home = std::ffi::CString::new(home().to_string_lossy().as_bytes()).unwrap_or_default();
        let mut fd = -1;
        let ws = libc::winsize { ws_row: 24, ws_col: 80, ws_xpixel: 0, ws_ypixel: 0 };
        let pid = unsafe { libc::forkpty(&mut fd, std::ptr::null_mut(), std::ptr::null_mut(), &ws as *const _ as *mut _) };
        if pid < 0 { return Err(io::Error::last_os_error()) }
        if pid == 0 {
            // Child: only async-signal-safe calls from here to exec.
            unsafe {
                for s in [libc::SIGPIPE, libc::SIGCHLD, libc::SIGINT, libc::SIGHUP] { libc::signal(s, libc::SIG_DFL); }
                libc::chdir(home.as_ptr());
                libc::setenv(c"TERM".as_ptr(), c"xterm-256color".as_ptr(), 1);
                libc::execl(shell.as_ptr(), c"-sh".as_ptr(), std::ptr::null::<libc::c_char>());
                libc::_exit(127);
            }
        }
        unsafe {
            libc::fcntl(fd, libc::F_SETFL, libc::O_NONBLOCK);
            libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC);
        }
        Ok(Terminal { scr: Screen::new(80, 24), parser: vte::Parser::new(), fd, pid, back: 0, sel: None, out: vec![] })
    }
    fn send(&mut self, b: &[u8]) { if self.out.len() < 1 << 20 { self.out.extend_from_slice(b) } self.flush() }
    /// The pipe can be full when a lot is pasted: keep the rest for later.
    fn flush(&mut self) {
        while !self.out.is_empty() {
            let n = unsafe { libc::write(self.fd, self.out.as_ptr().cast(), self.out.len()) };
            if n <= 0 { break }
            self.out.drain(..n as usize);
        }
    }
    fn metrics() -> (f32, i32) { (char_advance(Face::Mono, SIZE), line_height(Face::Mono, SIZE) + 1) }
    fn line(&self, i: usize) -> Option<&Vec<Cell>> { let h = self.scr.history.len(); if i < h { self.scr.history.get(i) } else { self.scr.grid.get(i - h) } }
    fn first(&self) -> usize { self.scr.history.len() - self.back }
    fn at(&self, x: i32, y: i32) -> (usize, usize) {
        let (cw, lh) = Self::metrics();
        (self.first() + ((y - PAD).max(0) / lh).min(self.scr.rows as i32 - 1) as usize, (((x - PAD).max(0) as f32 / cw).round() as usize).min(self.scr.cols))
    }
    fn selected(&self) -> String {
        let Some((a, b)) = self.sel.map(|(a, b)| (a.min(b), a.max(b))) else { return String::new() };
        (a.0..=b.0).filter_map(|i| {
            let l = self.line(i)?;
            let (s, e) = (if i == a.0 { a.1 } else { 0 }, if i == b.0 { b.1 } else { l.len() });
            Some(l[s.min(l.len())..e.min(l.len()).max(s.min(l.len()))].iter().map(|c| c.ch).collect::<String>().trim_end().to_string())
        }).collect::<Vec<_>>().join("\n")
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        let pid = self.pid;
        unsafe { libc::close(self.fd); libc::kill(pid, libc::SIGHUP); }
        std::thread::spawn(move || unsafe { libc::waitpid(pid, std::ptr::null_mut(), 0) });
    }
}

impl App for Terminal {
    fn title(&self) -> String { self.scr.title.clone().unwrap_or_else(|| "Terminal".into()) }
    fn menus(&self) -> Vec<Menu> { vec![(tr("Ubah"), vec![item(tr("Salin"), Some('c'), 1), item(tr("Tempel"), Some('v'), 2), separator(), item(tr("Bersihkan"), Some('k'), 3)])] }
    fn command(&mut self, cmd: u32, cx: &mut Cx) -> bool {
        match cmd {
            1 => { let s = self.selected(); if !s.is_empty() { *cx.clipboard = s } }
            2 => {
                // An escape inside pasted text could end bracketed paste early.
                let s: String = cx.clipboard.replace('\n', "\r").chars().filter(|c| *c != '\x1b').collect();
                let s = if self.scr.paste { format!("\x1b[200~{s}\x1b[201~") } else { s };
                self.back = 0;
                self.send(s.as_bytes())
            }
            _ => { self.scr.history.clear(); self.back = 0; self.sel = None; self.send(b"\x0c") }
        }
        true
    }
    fn draw(&mut self, c: &mut Canvas) {
        let (bg, fg) = (0xff1b1e27, 0xffd5d8df);
        c.fill(c.bounds(), bg);
        let (cw, lh) = Self::metrics();
        let first = self.first();
        let sel = self.sel.map(|(a, b)| (a.min(b), a.max(b)));
        let px = |i: usize| PAD + (i as f32 * cw).round() as i32;
        let mut buf = [0; 4];
        for r in 0..self.scr.rows {
            let y = PAD + r as i32 * lh;
            let Some(l) = self.line(first + r) else { break };
            for (i, cell) in l.iter().enumerate().take(self.scr.cols) {
                let here = (first + r, i);
                let b = rect(px(i), y, px(i + 1) - px(i), lh);
                if cell.bg != DEF { c.fill(b, cell.bg) }
                if sel.is_some_and(|(a, b)| here >= a && here < b) { c.fill(b, 0x806d9bf0) }
                if cell.ch != ' ' { c.text(b.x, y, Face::Mono, SIZE, if cell.fg == DEF { if cell.bold { 0xffffffff } else { fg } } else { cell.fg }, cell.ch.encode_utf8(&mut buf)); }
            }
        }
        if self.scr.show_cursor && self.back == 0 { c.fill(rect(px(self.scr.x), PAD + self.scr.y as i32 * lh, cw.ceil() as i32, lh), 0xa0d5d8df) }
    }
    fn event(&mut self, e: Event, _cx: &mut Cx) -> bool {
        match e {
            Event::Key { key, mods } if !mods.cmd => {
                let arrow = |c: char| if self.scr.app_keys { format!("\x1bO{c}") } else { format!("\x1b[{c}") };
                let s = match key {
                    Key::Char(c) if mods.ctrl => match c.to_ascii_lowercase() { c @ 'a'..='z' => ((c as u8 - b'a' + 1) as char).to_string(), ' ' | '@' => "\0".into(), '[' => "\x1b".into(), '\\' => "\x1c".into(), ']' => "\x1d".into(), _ => return false },
                    Key::Char(c) => c.to_string(),
                    Key::Enter => "\r".into(), Key::Backspace => "\x7f".into(), Key::Tab => if mods.shift { "\x1b[Z".into() } else { "\t".into() }, Key::Esc => "\x1b".into(),
                    Key::Up => arrow('A'), Key::Down => arrow('B'), Key::Right => arrow('C'), Key::Left => arrow('D'), Key::Home => arrow('H'), Key::End => arrow('F'),
                    Key::PgUp => "\x1b[5~".into(), Key::PgDn => "\x1b[6~".into(), Key::Delete => "\x1b[3~".into(),
                    Key::F(n) => match n { 1..=4 => format!("\x1bO{}", (b'P' + n - 1) as char), 5 => "\x1b[15~".into(), 6..=10 => format!("\x1b[{}~", n + 11), _ => format!("\x1b[{}~", n + 12) },
                };
                self.back = 0;
                self.sel = None;
                self.send(s.as_bytes());
            }
            Event::Down { x, y, .. } => { let p = self.at(x, y); self.sel = Some((p, p)) }
            Event::Move { x, y, held: true } => { let p = self.at(x, y); if let Some(s) = &mut self.sel { s.1 = p } }
            Event::Up { .. } => if self.sel.is_some_and(|(a, b)| a == b) { self.sel = None },
            Event::Wheel { dy, .. } => {
                if self.scr.alt.is_some() { let s = if dy > 0 { b"\x1b[A" } else { b"\x1b[B" }; self.send(&s.repeat(3)) }
                else { self.back = (self.back as i32 + dy * 3).clamp(0, self.scr.history.len() as i32) as usize }
            }
            _ => return false,
        }
        true
    }
    fn resized(&mut self, w: i32, h: i32) {
        let (cw, lh) = Self::metrics();
        let (c, r) = ((((w - 2 * PAD) as f32 / cw) as usize).max(10), (((h - 2 * PAD) / lh) as usize).max(3));
        self.scr.resize(c, r);
        self.back = 0;
        let ws = libc::winsize { ws_row: r as u16, ws_col: c as u16, ws_xpixel: 0, ws_ypixel: 0 };
        unsafe { libc::ioctl(self.fd, libc::TIOCSWINSZ, &ws) };
    }
    fn fd(&self) -> Option<i32> { Some(self.fd) }
    fn readable(&mut self, cx: &mut Cx) -> bool {
        let mut buf = [0u8; 16384];
        // Bounded, so that `yes` cannot freeze the rest of the desktop.
        for _ in 0..8 {
            let n = unsafe { libc::read(self.fd, buf.as_mut_ptr().cast(), buf.len()) };
            if n < 0 && io::Error::last_os_error().kind() == io::ErrorKind::WouldBlock { break }
            if n <= 0 { cx.close(); return false }
            self.parser.advance(&mut self.scr, &buf[..n as usize]);
        }
        let r = std::mem::take(&mut self.scr.reply);
        self.send(&r);
        true
    }
    fn tick(&mut self) -> bool { self.flush(); false }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn run(cols: usize, rows: usize, s: &str) -> Screen { let mut t = Screen::new(cols, rows); vte::Parser::new().advance(&mut t, s.as_bytes()); t }
    #[test] fn wrapping_and_scrolling() {
        assert_eq!(run(5, 3, "abcdefg").text(), "abcde\nfg\n");
        let t = run(5, 2, "1\r\n2\r\n3"); assert_eq!(t.text(), "2\n3"); assert_eq!(t.history.len(), 1);
        assert_eq!(run(5, 2, "abcde\r\nx").text(), "abcde\nx"); // no blank line after a full one
    }
    #[test] fn editing_sequences() {
        assert_eq!(run(8, 2, "abcdef\x1b[3G\x1b[2P").text(), "abef\n");
        assert_eq!(run(8, 2, "abc\x1b[1G\x1b[2@").text(), "  abc\n");
        assert_eq!(run(8, 3, "a\r\nb\r\nc\x1b[2;1H\x1b[M").text(), "a\nc\n");
        assert_eq!(run(8, 3, "a\r\nb\r\nc\x1b[1;1H\x1b[M").history.len(), 0);
        assert_eq!(run(8, 3, "main\x1b[?1049hfull\x1b[?1049l!").text(), "main!\n\n");
        assert_eq!(run(4, 4, "\x1b[2;3r\x1b[3;1Hx\ny").text(), "\nx\n y\n");
    }
    const NOISE: &[u8] = b"0123456789999;:?hlmHJKLMPSTXr@ABCDEFGZIdefacngqtsu`\x1b[\r\n\t\x08\xc3\xa9\xe4\xb8\xad";
    #[test] fn survives_noise_and_resizing() {
        let mut t = Screen::new(20, 6);
        let mut p = vte::Parser::new();
        let mut s = 12345u32;
        for round in 0..3000 {
            let mut b = vec![0x1b, b'['];
            for _ in 0..12 { s ^= s << 13; s ^= s >> 17; s ^= s << 5; b.push(NOISE[s as usize % NOISE.len()]) }
            p.advance(&mut t, &b);
            if round % 50 == 0 { t.resize(10 + s as usize % 60, 3 + s as usize % 20) }
            assert!(t.x < t.cols && t.y < t.rows && t.grid.len() == t.rows && t.grid.iter().all(|l| l.len() == t.cols));
        }
    }
}
