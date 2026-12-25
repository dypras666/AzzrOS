use super::users::Users;
use crate::{app::*, gfx::*, lang::LANGS, wallpaper};
use std::io::{BufRead, BufReader, Read};
use std::process::{Command, Stdio};
use std::sync::mpsc::{channel, Receiver};

#[derive(Default)]
pub struct SettingsApp { w: i32, h: i32, page: usize, thumbs: Vec<Canvas>, net: Vec<(String, String)>, kernel: Kernel, users: Users }
const PAGES: [&str; 7] = ["Tampilan", "Latar Belakang", "Waktu", "Jaringan", "Bahasa", "Kernel", "Pengguna"];
const KERNEL: usize = 5;
const USERS: usize = 6;

/// What the `kernel` command said; it does the work, so that a slow download never holds up the desktop.
#[derive(Default)]
struct Kernel {
    running: String, factory: String, pending: String, bad: String, latest: String, error: String,
    newer: bool, checked: bool, edge: bool, undone: bool, stage: Option<(String, u32)>, job: Option<Receiver<Option<String>>>,
}

impl Kernel {
    fn start(&mut self, args: &[&str]) {
        if self.job.is_some() { return }
        self.error.clear();
        let mut c = Command::new(std::env::var_os("AMR_KERNEL").unwrap_or_else(|| "/bin/kernel".into()));
        c.args(args).arg("-m").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            match c.spawn() {
                Ok(mut p) => {
                    for l in p.stdout.take().into_iter().flat_map(|o| BufReader::new(o).lines()).map_while(Result::ok) { let _ = tx.send(Some(l)); }
                    let mut e = String::new();
                    if let Some(x) = p.stderr.take() { let _ = x.take(4096).read_to_string(&mut e); }
                    if !p.wait().is_ok_and(|s| s.success()) { let _ = tx.send(Some(format!("error {}", e.trim().trim_start_matches("kernel: ")))); }
                }
                Err(e) => { let _ = tx.send(Some(format!("error {e}"))); }
            }
            let _ = tx.send(None);
        });
        self.job = Some(rx);
    }
    fn poll(&mut self) -> bool {
        let Some(rx) = &self.job else { return false };
        let got: Vec<_> = rx.try_iter().collect();
        for l in &got {
            let Some(l) = l else { self.job = None; self.stage = None; continue };
            let (k, v) = l.split_once(' ').unwrap_or((l, ""));
            match k {
                "running" => { self.running = v.into(); self.pending.clear(); self.bad.clear() }
                "factory" => self.factory = v.into(), "pending" => self.pending = v.into(), "bad" => self.bad = v.into(),
                "latest" => { self.latest = v.into(); self.checked = true }
                "newer" => self.newer = v == "1",
                "done" => { if v != self.running { self.pending = v.into() } self.newer = false; self.undone = false }
                "stage" => if let Some((s, p)) = v.split_once(' ') { self.stage = Some((s.into(), p.parse().unwrap_or(0))) },
                "error" => self.error = v.into(),
                _ => {}
            }
        }
        !got.is_empty()
    }
    fn branch(&self) -> &'static str { if self.edge { "edge" } else { "current" } }
    fn status(&self) -> String {
        if let Some((s, p)) = &self.stage { return trf(match s.as_str() { "download" => "Mengunduh {}%", "unpack" => "Membongkar {}%", _ => "Memasang {}%" }, p) }
        if self.job.is_some() { return tr("Memeriksa…").into() }
        if !self.error.is_empty() { return trf("Gagal: {}", &self.error) }
        if self.undone { return tr("Kernel bawaan dipakai setelah mulai ulang.").into() }
        if !self.pending.is_empty() { return trf("{} dipakai setelah mulai ulang.", &self.pending) }
        if self.checked { return if self.newer { trf("Tersedia: {}", &self.latest) } else { tr("Kernel ini sudah yang terbaru.").into() } }
        if !self.bad.is_empty() { return trf("{} gagal dijalankan dan tidak dipakai.", &self.bad) }
        String::new()
    }
    /// The main button: what makes sense next.
    fn next(&self) -> &'static str { if !self.pending.is_empty() || self.undone { "Mulai Ulang" } else if self.checked && self.newer { "Pasang" } else { "Periksa" } }
}

const SIDE: i32 = 176;

fn seg(i: i32) -> Rect { rect(SIDE + 28 + i * 140, 74, 128, 34) }
fn swatch(i: i32) -> Rect { rect(SIDE + 28 + i * 44, 172, 30, 30) }
fn thumb(i: i32) -> Rect { rect(SIDE + 28 + (i % 2) * 200, 70 + (i / 2) * 150, 184, 115) }
fn tongue(i: i32) -> Rect { rect(SIDE + 28 + (i % 2) * 200, 74 + (i / 2) * 46, 188, 36) }
fn action(i: i32) -> Rect { rect(SIDE + 28 + i * 164, 300, 152, 34) }
fn branch(i: i32) -> Rect { rect(SIDE + 28 + i * 140, 136, 128, 34) }
fn other_computers(h: i32) -> Rect { rect(SIDE + 28, h - 58, text_width(Face::Ui, 13.0, tr("Komputer Lain…")) + 32, 34) }
fn step(i: i32) -> Rect { rect(SIDE + 28 + i * 152, 80, 40, 34) }

/// Interface names and IPv4 addresses.
pub(super) fn addresses() -> Vec<(String, String)> {
    let mut out = vec![];
    unsafe {
        let mut p: *mut libc::ifaddrs = std::ptr::null_mut();
        if libc::getifaddrs(&mut p) != 0 { return out }
        let mut q = p;
        while !q.is_null() {
            let a = &*q;
            if !a.ifa_addr.is_null() && (*a.ifa_addr).sa_family as i32 == libc::AF_INET && a.ifa_flags & libc::IFF_LOOPBACK as u32 == 0 {
                let ip = u32::from_be((*(a.ifa_addr as *const libc::sockaddr_in)).sin_addr.s_addr);
                out.push((std::ffi::CStr::from_ptr(a.ifa_name).to_string_lossy().into_owned(), std::net::Ipv4Addr::from(ip).to_string()));
            }
            q = a.ifa_next;
        }
        libc::freeifaddrs(p);
    }
    out
}

impl App for SettingsApp {
    fn title(&self) -> String { tr(PAGES[self.page]).into() }
    fn draw(&mut self, c: &mut Canvas) {
        let t = theme();
        let s = CURRENT.with(|s| s.borrow().clone());
        c.fill(rect(0, 0, SIDE, c.h), t.panel);
        c.fill(rect(SIDE, 0, 1, c.h), t.line);
        for (i, p) in PAGES.iter().enumerate() {
            let r = rect(10, 12 + i as i32 * 34, SIDE - 20, 30);
            let on = i == self.page;
            if on { c.rrect(r, 7, t.accent) }
            c.text_in(rect(r.x + 12, r.y, r.w - 16, r.h), Face::Ui, 13.0, if on { 0xffffffff } else { t.text }, tr(p));
        }
        let x = SIDE + 28;
        c.text(x, 20, Face::Bold, 19.0, t.text, tr(PAGES[self.page]));
        match self.page {
            0 => {
                button(c, seg(0), tr("Terang"), !s.dark);
                button(c, seg(1), tr("Gelap"), s.dark);
                c.text(x, 138, Face::Ui, 13.0, t.dim, tr("Warna aksen"));
                for (i, a) in ACCENTS.iter().enumerate() {
                    let r = swatch(i as i32);
                    c.rrect(r, 15, *a);
                    if i == s.accent { c.rrect_outline(r.inset(-4), 19, 2.0, *a) }
                }
            }
            1 => {
                if self.thumbs.is_empty() { self.thumbs = (0..wallpaper::NAMES.len()).map(|i| wallpaper::draw(i, 184, 115)).collect() }
                for (i, th) in self.thumbs.iter().enumerate() {
                    let r = thumb(i as i32);
                    c.blit_rounded(th, r.x, r.y, 9);
                    if i == s.wallpaper { c.rrect_outline(r.inset(-4), 12, 2.5, t.accent) }
                    c.text_center(rect(r.x, r.bottom() + 6, r.w, 18), Face::Ui, 12.0, t.text, tr(wallpaper::NAMES[i]));
                }
            }
            2 => {
                button(c, step(0), "−", false);
                button(c, step(1), "+", false);
                c.text_center(rect(step(0).right(), 80, 112, 34), Face::Bold, 15.0, t.text, &format!("UTC{:+}", s.utc_offset));
                c.text(x, 132, Face::Ui, 13.0, t.dim, tr("WIB +7, WITA +8, WIT +9"));
            }
            4 => for (i, l) in LANGS.iter().enumerate() { button(c, tongue(i as i32), l.1, i == s.lang) },
            USERS => self.users.draw(c, x),
            KERNEL => {
                let k = &self.kernel;
                for (i, (n, v)) in [("Sedang dipakai", &k.running), ("Bawaan", &k.factory)].into_iter().enumerate() {
                    let y = 70 + i as i32 * 26;
                    c.text(x, y, Face::Bold, 13.0, t.text, tr(n));
                    c.text_in(rect(x + 130, y - 2, c.w - x - 144, 20), Face::Ui, 13.0, t.dim, v);
                }
                button(c, branch(0), tr("Stabil"), !k.edge);
                button(c, branch(1), tr("Terbaru"), k.edge);
                let (a, b) = two_lines(Face::Ui, 13.0, &k.status(), c.w - x - 24);
                c.text_in(rect(x, 194, c.w - x - 24, 20), Face::Ui, 13.0, if k.error.is_empty() { t.text } else { 0xffd9484d }, &a);
                c.text_in(rect(x, 214, c.w - x - 24, 20), Face::Ui, 13.0, if k.error.is_empty() { t.text } else { 0xffd9484d }, &b);
                if let Some((stage, p)) = &k.stage {
                    // Three stages share one bar; downloading takes the longest.
                    let (from, len) = match stage.as_str() { "download" => (0, 60), "unpack" => (60, 30), _ => (90, 10) };
                    let r = rect(x, 250, c.w - x - 28, 8);
                    c.rrect(r, 4, t.line);
                    c.rrect(rect(r.x, r.y, (r.w * (from + len * *p as i32 / 100) / 100).max(8), 8), 4, t.accent);
                }
                if k.job.is_none() {
                    button(c, action(0), tr(k.next()), true);
                    if !k.undone && (k.running != k.factory || !k.pending.is_empty()) { button(c, action(1), tr("Pakai Bawaan"), false) }
                }
                let (a, b) = two_lines(Face::Ui, 12.0, tr("Bila kernel baru gagal, yang lama dipakai lagi otomatis."), c.w - x - 24);
                c.text(x, 352, Face::Ui, 12.0, t.dim, &a);
                c.text(x, 370, Face::Ui, 12.0, t.dim, &b);
            }
            _ => {
                if self.net.is_empty() { c.text(x, 74, Face::Ui, 13.0, t.dim, tr("Belum tersambung. Colokkan kabel LAN.")); }
                button(c, other_computers(c.h), tr("Komputer Lain…"), false);
                for (i, (n, a)) in self.net.iter().enumerate() {
                    let r = rect(x, 70 + i as i32 * 52, (c.w - x - 28).max(100), 44);
                    c.rrect(r, 8, t.panel);
                    c.circle(r.x as f32 + 18.0, r.y as f32 + 22.0, 4.5, 0xff4fbf5a);
                    c.text_in(rect(r.x + 34, r.y, 120, r.h), Face::Bold, 13.0, t.text, n);
                    c.text_in(rect(r.x + 160, r.y, r.w - 170, r.h), Face::Mono, 13.0, t.dim, a);
                }
            }
        }
    }
    fn event(&mut self, e: Event, cx: &mut Cx) -> bool {
        if let (Event::Key { key, mods }, USERS) = (e, self.page) { return self.users.key(key, mods) }
        let Event::Down { x, y, .. } = e else { return false };
        if x < SIDE {
            let i = (y - 12).div_euclid(34);
            if (0..PAGES.len() as i32).contains(&i) { self.page = i as usize; self.net = addresses(); if self.page == USERS { self.users.reload() } if self.page == KERNEL && self.kernel.running.is_empty() { self.kernel.start(&["status"]) } }
            return true;
        }
        let old = cx.settings.clone();
        let pick = |n: i32, f: fn(i32) -> Rect| (0..n).find(|i| f(*i).contains(x, y));
        match self.page {
            0 => {
                if let Some(i) = pick(2, seg) { cx.settings.dark = i == 1 }
                if let Some(i) = pick(ACCENTS.len() as i32, swatch) { cx.settings.accent = i as usize }
            }
            1 => if let Some(i) = pick(wallpaper::NAMES.len() as i32, thumb) { cx.settings.wallpaper = i as usize },
            2 => if let Some(i) = pick(2, step) { cx.settings.utc_offset = (cx.settings.utc_offset + 2 * i - 1).clamp(-12, 14) },
            3 if other_computers(self.h).contains(x, y) => cx.actions.push(Action::Open(AppKind::Network, None)),
            4 => if let Some(i) = pick(LANGS.len() as i32, tongue) { cx.settings.lang = i as usize },
            USERS => { self.users.click(x, y, SIDE + 28, self.w - SIDE - 56); }
            KERNEL if self.kernel.job.is_none() => {
                let k = &mut self.kernel;
                if let Some(i) = pick(2, branch) { if k.edge != (i == 1) { k.edge = i == 1; k.checked = false; k.error.clear() } }
                match pick(2, action) {
                    Some(0) => match k.next() { "Mulai Ulang" => cx.actions.push(Action::Restart), "Pasang" => k.start(&["update", k.branch()]), _ => k.start(&["check", k.branch()]) },
                    Some(1) if !k.undone && (k.running != k.factory || !k.pending.is_empty()) => { k.start(&["rollback"]); k.pending.clear(); k.undone = k.running != k.factory; k.checked = false }
                    _ => {}
                }
            }
            _ => {}
        }
        if *cx.settings != old { remember(cx.settings); cx.actions.push(Action::SettingsChanged) }
        true
    }
    fn resized(&mut self, w: i32, h: i32) { (self.w, self.h) = (w, h) }
    fn tick(&mut self) -> bool {
        if self.kernel.poll() && self.page == KERNEL { return true }
        if self.users.poll() && self.page == USERS { return true }
        if self.page != 3 { return false }
        let n = addresses();
        let ch = n != self.net;
        self.net = n;
        ch
    }
}

// `draw` has no access to the live settings, so keep the last known copy.
thread_local!(static CURRENT: std::cell::RefCell<Settings> = std::cell::RefCell::new(Settings::load()));
fn remember(s: &Settings) { CURRENT.with(|c| *c.borrow_mut() = s.clone()) }
