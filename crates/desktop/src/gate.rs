// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! What stands in front of the desktop: the wizard of the first start, the login screen and the lock.
//!
//! All three are one flat column along the left edge of the screen. There is no blur, shadow or animation in it, and
//! it is painted only when something in it changes, so that it is as quick on a small board as on a large one.
use crate::{app::*, field::*, gfx::*, lang, siger, wallpaper};
use accounts::{Error, User};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;

/// What the system has to do for these screens. `check` and `create` are slow and run on a thread of their own.
pub trait System: Send + Sync {
    fn users(&self) -> Vec<User>;
    fn host(&self) -> String;
    /// The look and language for when nobody is logged in.
    fn defaults(&self) -> Settings;
    /// Who is to be let in without a password; asked once.
    fn autologin(&self) -> Option<String>;
    fn check(&self, user: &str, password: &str) -> Result<(), Error>;
    fn create(&self, n: &New) -> Result<(), Error>;
    /// Make this process the user's. There is no way back.
    fn enter(&self, user: &str) -> Result<(), Error>;
}

/// The wizard's answers.
#[derive(Clone)]
pub struct New { pub full: String, pub user: String, pub password: String, pub host: String, pub autologin: bool, pub settings: Settings }

#[derive(Clone, Copy, PartialEq, Debug)]
enum Page { Language, Computer, Account, Look, Login, Lock }
const STEPS: [Page; 4] = [Page::Language, Page::Computer, Page::Account, Page::Look];

/// Something that can be clicked, or reached with the Tab key.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Hit { Lang(usize), Field(usize), Step(i32), Auto, Dark(bool), Accent(usize), Wall(usize), Person(usize), Next, Back, Reboot, Off }

const HOST: usize = 0;
const FULL: usize = 1;
const USER: usize = 2;
const PASS: usize = 3;
const AGAIN: usize = 4;

/// "Tabik Pun", the greeting of Lampung, in its own script.
pub const TABIK_PUN: &str = "\u{ef86}\u{ef84}\u{ef94}\u{ef80}\u{ef9f} \u{ef83}\u{ef95}\u{ef9d}";

/// What the desktop has to do after an input.
pub enum Out { Nothing, Draw, Look(Settings), Enter(String, Option<Settings>), Unlock, Power(Power) }

enum Part { Text(i32, i32, Face, f32, Color, String), Hit(Rect, Hit) }

pub struct Gate {
    sys: Arc<dyn System>, page: Page, focus: Hit, keys: bool, fields: [Field; 5], own_name: bool, auto: bool, settings: Settings,
    users: Vec<User>, sel: usize, error: String, clock: String, job: Option<Receiver<Result<(), Error>>>, thumbs: Vec<Canvas>,
}

/// An account error in the user's language.
pub fn explain(e: &Error) -> String {
    match e {
        Error::BadName => tr("Nama pengguna diawali huruf, lalu hanya a-z, 0-9, - dan _."), Error::NameTaken => tr("Nama pengguna itu sudah dipakai."),
        Error::BadFullName => tr("Nama lengkap tidak boleh berisi : atau koma."), Error::BadHost => tr("Nama komputer hanya boleh berisi a-z, 0-9 dan -."),
        Error::ShortPassword => tr("Kata sandi minimal 6 karakter."), Error::BadPassword => tr("Kata sandi berisi karakter yang tidak bisa diketik."),
        Error::WrongPassword => tr("Kata sandi salah."), Error::NoUser => tr("Akun itu tidak ada."), Error::LastAdmin => tr("Ini satu-satunya admin di komputer ini."),
        Error::InUse => tr("Akun itu masih menjalankan program."), Error::NotAllowed => tr("Hanya admin yang boleh melakukan itu."),
        Error::Other(s) => return trf("Gagal: {}", s),
    }.into()
}

impl Gate {
    fn new(sys: Arc<dyn System>, page: Page, focus: Hit, settings: Settings) -> Self {
        let fields = [Field { text: sys.host(), secret: false }, Field::default(), Field::default(), Field::secret(), Field::secret()];
        let mut g = Gate { users: sys.users(), sys, page, focus, keys: false, fields, own_name: false, auto: false, settings, sel: 0, error: String::new(), clock: String::new(), job: None, thumbs: vec![] };
        g.clock = g.time();
        g
    }
    pub fn setup(sys: Arc<dyn System>, settings: Settings) -> Self {
        let mut g = Self::new(sys, Page::Language, Hit::Lang(settings.lang), settings);
        if std::env::var_os("AMR_VOLATILE").is_some() { g.error = tr("Penyimpanan tidak ditemukan. Berkas hilang saat komputer mati.").into() }
        g
    }
    pub fn login(sys: Arc<dyn System>, settings: Settings) -> Self { Self::new(sys, Page::Login, Hit::Field(PASS), settings) }
    pub fn lock(sys: Arc<dyn System>, settings: Settings, user: &str) -> Self {
        let mut g = Self::new(sys, Page::Lock, Hit::Field(PASS), settings);
        g.users.retain(|u| u.name == user);
        g
    }

    /// The part of the screen that is painted here; the wallpaper shows beside it if there is room.
    pub fn panel(w: i32, h: i32) -> Rect { let m = Self::margin(w); rect(0, 0, if w < 900 { w } else { 420 + 2 * m }, h) }
    fn margin(w: i32) -> i32 { if w >= 900 { 72 } else { 32 } }

    fn time(&self) -> String {
        let (time, date) = lang::now(self.settings.utc_offset);
        format!("{time}|{date}")
    }

    // ---- layout --------------------------------------------------------------------------

    /// Everything on the page, top to bottom. Painting, clicking and the Tab key all follow this list.
    fn parts(&self, w: i32, h: i32) -> Vec<Part> {
        let t = theme();
        let (x, col) = (Self::margin(w), 420.min(w - 2 * Self::margin(w)));
        let tight = h < 660;
        let gap = if tight { 8 } else { 14 };
        let mut y = if tight { 60 } else { 124 };
        let mut v = vec![];
        let (time, date) = self.clock.split_once('|').unwrap_or(("", ""));
        let wide = |s: &str| (text_width(Face::Ui, 13.0, s) + 36).max(112);

        macro_rules! text { ($face:expr, $size:expr, $col:expr, $s:expr, $h:expr) => {{ v.push(Part::Text(x, y, $face, $size, $col, $s.to_string())); y += $h; }} }
        let tabik = |v: &mut Vec<Part>, x: i32, y: i32, size: f32| {
            let s = tr("Tabik Pun");
            v.push(Part::Text(x, y, Face::Bold, size, t.accent, s.into()));
            v.push(Part::Text(x + text_width(Face::Bold, size, s) + 16, y, Face::Ui, size, t.accent, TABIK_PUN.into()));
        };
        macro_rules! prose { ($size:expr, $col:expr, $s:expr) => {{ let (a, b) = two_lines(Face::Ui, $size, $s, col); text!(Face::Ui, $size, $col, a, 20); if !b.is_empty() { text!(Face::Ui, $size, $col, b, 20) } }} }
        macro_rules! head { ($title:expr, $about:expr) => {{ text!(Face::Bold, 28.0, t.text, $title, 42); prose!(14.0, t.dim, $about); y += if tight { 10 } else { 24 }; }} }
        macro_rules! field { ($label:expr, $i:expr) => {{ text!(Face::Ui, 13.0, t.dim, $label, 21); v.push(Part::Hit(rect(x, y, col, 36), Hit::Field($i))); y += 36 + gap; }} }

        match self.page {
            Page::Language => {
                // A low screen has no room for it above the languages.
                if !tight { tabik(&mut v, x, y, 24.0); y += 48 }
                head!(tr("Selamat datang"), tr("Pilih bahasa untuk komputer ini."));
                for i in 0..lang::LANGS.len() { v.push(Part::Hit(rect(x, y, col, 36), Hit::Lang(i))); y += 40 }
                y += gap;
            }
            Page::Computer => {
                head!(tr("Komputer ini"), tr("Dengan nama ini komputer dikenali di jaringan."));
                field!(tr("Nama komputer"), HOST);
                text!(Face::Ui, 13.0, t.dim, tr("Zona waktu"), 21);
                v.push(Part::Hit(rect(x, y, 40, 36), Hit::Step(-1)));
                v.push(Part::Hit(rect(x + 136, y, 40, 36), Hit::Step(1)));
                let z = format!("UTC{:+}", self.settings.utc_offset);
                v.push(Part::Text(x + 40 + (96 - text_width(Face::Bold, 15.0, &z)) / 2, y + 9, Face::Bold, 15.0, t.text, z));
                v.push(Part::Text(x + 196, y + 10, Face::Ui, 14.0, t.text, trf("Sekarang {}", time)));
                y += 36 + 10;
                prose!(13.0, t.dim, tr("WIB +7, WITA +8, WIT +9"));
                y += gap;
            }
            Page::Account => {
                head!(tr("Buat akun"), tr("Akun pertama ini menjadi admin."));
                let all = [(tr("Nama lengkap"), FULL), (tr("Nama pengguna"), USER), (tr("Kata sandi"), PASS), (tr("Ulangi kata sandi"), AGAIN)];
                // Two to a row where the screen is too low for four rows.
                if tight {
                    let half = (col - 12) / 2;
                    for two in all.chunks(2) {
                        for (n, (label, i)) in two.iter().enumerate() {
                            let x = x + n as i32 * (half + 12);
                            v.push(Part::Text(x, y, Face::Ui, 13.0, t.dim, ellipsize(Face::Ui, 13.0, label, half)));
                            v.push(Part::Hit(rect(x, y + 21, half, 36), Hit::Field(*i)));
                        }
                        y += 57 + gap;
                    }
                } else { for (label, i) in all { field!(label, i) } }
                v.push(Part::Hit(rect(x, y, col, 38), Hit::Auto));
                y += 40;
            }
            Page::Look => {
                head!(tr("Tampilan"), tr("Semua ini bisa diubah lagi di Pengaturan."));
                for (i, d) in [false, true].into_iter().enumerate() { v.push(Part::Hit(rect(x + i as i32 * 140, y, 128, 36), Hit::Dark(d))) }
                y += 36 + gap + 6;
                text!(Face::Ui, 13.0, t.dim, tr("Warna aksen"), 26);
                for i in 0..ACCENTS.len() { v.push(Part::Hit(rect(x + i as i32 * 44, y, 30, 30), Hit::Accent(i))) }
                y += 30 + gap + 6;
                text!(Face::Ui, 13.0, t.dim, tr("Latar Belakang"), 26);
                let (n, tw) = (wallpaper::NAMES.len() as i32, Self::thumb(col).0);
                for i in 0..n { v.push(Part::Hit(rect(x + i * (tw + 12), y, tw, Self::thumb(col).1), Hit::Wall(i as usize))) }
                y += Self::thumb(col).1 + gap + 4;
            }
            Page::Login | Page::Lock => {
                text!(Face::Bold, 56.0, t.text, time, 70);
                text!(Face::Ui, 15.0, t.dim, date, if tight { 34 } else { 64 });
                // Beside the date where the screen is low.
                if self.page == Page::Login { if tight { tabik(&mut v, x + text_width(Face::Ui, 15.0, date) + 24, y - 36, 17.0) } else { tabik(&mut v, x, y, 24.0); y += 48 } }
                if let [u] = &self.users[..] { text!(Face::Bold, 18.0, t.text, ellipsize(Face::Bold, 18.0, u.label(), col), 32) }
                else {
                    let room = (((h - y - 250) / 48).max(2) as usize).min(self.users.len());
                    let from = (self.sel + 1).saturating_sub(room);
                    for i in from..from + room { v.push(Part::Hit(rect(x, y, col, 44), Hit::Person(i))); y += 48 }
                    y += gap;
                }
                field!(tr("Kata sandi"), PASS);
            }
        }

        // Always the same room for a message, so that the buttons do not jump when there is one.
        let (a, b) = two_lines(Face::Ui, 13.0, &self.error, col);
        for (i, s) in [a, b].into_iter().enumerate() { if !s.is_empty() { v.push(Part::Text(x, y + 18 * i as i32, Face::Ui, 13.0, if t.dark { 0xffff7b80 } else { 0xffc4343a }, ellipsize(Face::Ui, 13.0, &s, col))) } }
        y += if tight { 38 } else { 44 };
        let next = wide(self.next_label());
        v.push(Part::Hit(rect(x, y, next, 36), Hit::Next));
        if matches!(self.page, Page::Computer | Page::Account | Page::Look) { v.push(Part::Hit(rect(x + next + 12, y, wide(tr("Kembali")), 36), Hit::Back)) }
        if self.page == Page::Login {
            let (a, b) = (wide(tr("Mulai Ulang")), wide(tr("Matikan")));
            let y = (h - if tight { 52 } else { 84 }).max(y + 48);
            v.push(Part::Hit(rect(x, y, a, 34), Hit::Reboot));
            v.push(Part::Hit(rect(x + a + 12, y, b, 34), Hit::Off));
        }
        v
    }
    fn thumb(col: i32) -> (i32, i32) { let w = (col + 12) / wallpaper::NAMES.len() as i32 - 12; (w, w * 5 / 8) }
    fn hits(&self, w: i32, h: i32) -> Vec<(Rect, Hit)> { self.parts(w, h).into_iter().filter_map(|p| if let Part::Hit(r, h) = p { Some((r, h)) } else { None }).collect() }
    fn next_label(&self) -> &'static str {
        match self.page {
            Page::Look if self.job.is_some() => tr("Menyiapkan…"), _ if self.job.is_some() => tr("Memeriksa…"),
            Page::Look => tr("Selesai"), Page::Login => tr("Masuk"), Page::Lock => tr("Buka Kunci"), _ => tr("Lanjut"),
        }
    }

    pub fn draw(&mut self, c: &mut Canvas, w: i32, h: i32) {
        let t = theme();
        let (p, m) = (Self::panel(w, h), Self::margin(w));
        c.fill(p, t.bg);
        if p.w < w { c.fill(rect(p.right() - 1, 0, 1, h), t.line) }
        // The siger of the wizard shows how far along it is: four steps, and four groups of points.
        let (width, bottom) = if h < 660 { (72, 52) } else { (132, 106) };
        siger::gold(c, m + width / 2, bottom, width, STEPS.iter().position(|s| *s == self.page).map_or(siger::STEPS, |i| i + 1));
        let col = 420.min(w - 2 * m);
        if self.page == Page::Look && self.thumbs.first().is_none_or(|c| c.w != Self::thumb(col).0) { self.thumbs = (0..wallpaper::NAMES.len()).map(|i| wallpaper::draw(i, Self::thumb(col).0, Self::thumb(col).1)).collect() }
        for part in self.parts(w, h) {
            let (r, hit) = match part { Part::Text(x, y, f, s, col, text) => { c.text(x, y, f, s, col, &text); continue } Part::Hit(r, h) => (r, h) };
            debug_assert!(r.bottom() <= h || h < 480, "{hit:?} is below the edge of the screen");
            let focused = self.focus == hit;
            let row = |c: &mut Canvas, on: bool, a: &str, b: &str| {
                if on { c.rrect(r, 7, t.accent) } else { c.rrect(r, 7, t.panel) }
                let w = text_width(Face::Ui, 14.0, a).min(r.w - 28);
                c.text_in(rect(r.x + 14, r.y, r.w - 28, r.h), Face::Ui, 14.0, if on { 0xffffffff } else { t.text }, a);
                if !b.is_empty() { c.text_in(rect(r.x + 14 + w + 10, r.y, r.w - w - 38, r.h), Face::Ui, 13.0, if on { 0xd0ffffff } else { t.dim }, b) }
            };
            match hit {
                Hit::Lang(i) => row(c, i == self.settings.lang, lang::LANGS[i].1, ""),
                Hit::Person(i) => { let u = &self.users[i]; row(c, i == self.sel, u.label(), if u.full.is_empty() { "" } else { &u.name }) }
                Hit::Field(i) => self.fields[i].draw(c, r, focused && self.job.is_none()),
                Hit::Auto => check_box(c, r, self.auto, tr("Masuk tanpa kata sandi saat komputer dinyalakan")),
                Hit::Step(d) => button(c, r, if d < 0 { "−" } else { "+" }, false),
                Hit::Dark(d) => button(c, r, tr(if d { "Gelap" } else { "Terang" }), d == self.settings.dark),
                Hit::Accent(i) => { c.rrect(r, 15, ACCENTS[i]); if i == self.settings.accent { c.rrect_outline(r.inset(-4), 19, 2.0, ACCENTS[i]) } }
                Hit::Wall(i) => { c.blit_rounded(&self.thumbs[i], r.x, r.y, 7); if i == self.settings.wallpaper { c.rrect_outline(r.inset(-4), 10, 2.0, t.accent) } }
                Hit::Next => button(c, r, self.next_label(), self.job.is_none()),
                Hit::Back => button(c, r, tr("Kembali"), false),
                Hit::Reboot => button(c, r, tr("Mulai Ulang"), false),
                Hit::Off => button(c, r, tr("Matikan"), false),
            }
            if focused && self.keys && !matches!(hit, Hit::Field(_)) { c.rrect_outline(r.inset(-4), 10, 2.0, t.text) }
        }
    }

    // ---- input ---------------------------------------------------------------------------

    pub fn click(&mut self, x: i32, y: i32, w: i32, h: i32) -> Out {
        if self.job.is_some() { return Out::Nothing }
        self.keys = false;
        // A little beyond the edges counts too: these are the first things a new user has to hit.
        let Some((_, hit)) = self.hits(w, h).into_iter().find(|(r, _)| r.inset(-3).contains(x, y)) else { return Out::Nothing };
        self.focus = hit;
        self.act(hit)
    }

    pub fn key(&mut self, key: Key, mods: Mods, w: i32, h: i32) -> Out {
        if self.job.is_some() { return Out::Nothing }
        if matches!(self.page, Page::Login | Page::Lock) && matches!(key, Key::Char(_) | Key::Backspace) { self.focus = Hit::Field(PASS) }
        // Up and down pick a person from anywhere, so that the password can be typed right after.
        if let (Page::Login, Key::Up | Key::Down, n @ 2..) = (self.page, key, self.users.len()) {
            self.focus = Hit::Field(PASS);
            self.keys = false;
            return self.act(Hit::Person((self.sel + if key == Key::Up { n - 1 } else { 1 }) % n));
        }
        let hits: Vec<Hit> = self.hits(w, h).into_iter().map(|h| h.1).collect();
        let at = hits.iter().position(|h| *h == self.focus).unwrap_or(0);
        let n = hits.len();
        let to = match key {
            Key::Tab if mods.shift => at + n - 1, Key::Tab => at + 1,
            Key::Up | Key::Left if !matches!((key, self.focus), (Key::Left, Hit::Field(_))) => at + n - 1,
            Key::Down | Key::Right if !matches!((key, self.focus), (Key::Right, Hit::Field(_))) => at + 1,
            Key::Enter => return match self.focus {
                Hit::Back | Hit::Reboot | Hit::Off | Hit::Step(_) => self.act(self.focus),
                // From one field to the next, and on when all are filled in.
                Hit::Field(_) if matches!(hits.get(at + 1), Some(Hit::Field(_))) => { self.focus = hits[at + 1]; Out::Draw }
                _ => self.act(Hit::Next),
            },
            Key::Esc => return self.act(Hit::Back),
            _ => {
                if let Hit::Field(i) = self.focus { return self.edit(i, key, mods) }
                return if key == Key::Char(' ') { self.act(self.focus) } else { Out::Nothing };
            }
        };
        self.keys = true;
        self.focus = hits[to % n];
        // Moving through a list chooses from it, as with the arrow keys in any other list.
        if matches!(self.focus, Hit::Lang(_) | Hit::Dark(_) | Hit::Accent(_) | Hit::Wall(_) | Hit::Person(_)) { return self.act(self.focus) }
        Out::Draw
    }

    fn edit(&mut self, i: usize, key: Key, mods: Mods) -> Out {
        let key = match key { Key::Char(c) if i == USER || i == HOST => match c.to_ascii_lowercase() { ' ' if i == HOST => Key::Char('-'), ' ' => return Out::Nothing, c => Key::Char(c) }, k => k };
        if !self.fields[i].key(key, mods) { return Out::Nothing }
        if i == USER { self.own_name = !self.fields[USER].text.is_empty() }
        if i == FULL && !self.own_name { self.fields[USER].text = accounts::suggest(&self.fields[FULL].text) }
        self.error.clear();
        Out::Draw
    }

    fn go(&mut self, p: Page) -> Out {
        self.page = p;
        self.error.clear();
        self.focus = match p { Page::Language => Hit::Lang(self.settings.lang), Page::Computer => Hit::Field(HOST), Page::Account => Hit::Field(FULL), Page::Look => Hit::Dark(self.settings.dark), _ => Hit::Field(PASS) };
        Out::Draw
    }
    fn refuse(&mut self, e: String, field: usize) -> Out { self.error = e; self.focus = Hit::Field(field); Out::Draw }

    fn act(&mut self, hit: Hit) -> Out {
        let old = self.settings.clone();
        match hit {
            Hit::Lang(i) => self.settings.lang = i,
            Hit::Dark(d) => self.settings.dark = d,
            Hit::Accent(i) => self.settings.accent = i,
            Hit::Wall(i) => self.settings.wallpaper = i,
            Hit::Step(d) => { self.settings.utc_offset = (self.settings.utc_offset + d).clamp(-12, 14); self.clock = self.time() }
            Hit::Auto => self.auto = !self.auto,
            Hit::Person(i) => { if i != self.sel { self.sel = i; self.fields[PASS].text.clear(); self.error.clear() } if !self.keys { self.focus = Hit::Field(PASS) } }
            Hit::Field(_) => {}
            Hit::Reboot => return Out::Power(Power::Reboot),
            Hit::Off => return Out::Power(Power::Off),
            Hit::Back => return match self.page { Page::Computer => self.go(Page::Language), Page::Account => self.go(Page::Computer), Page::Look => self.go(Page::Account), _ => Out::Nothing },
            Hit::Next => return self.next(),
        }
        if self.settings != old { return Out::Look(self.settings.clone()) }
        Out::Draw
    }

    fn next(&mut self) -> Out {
        let text = |i: usize| self.fields[i].text.clone();
        match self.page {
            Page::Language => self.go(Page::Computer),
            Page::Computer => match accounts::check_host(&text(HOST)) { Ok(()) => self.go(Page::Account), Err(e) => self.refuse(explain(&e), HOST) },
            Page::Account => {
                if let Err(e) = accounts::check_full(&text(FULL)) { return self.refuse(explain(&e), FULL) }
                if let Err(e) = accounts::check_name(&text(USER)) { return self.refuse(explain(&e), USER) }
                if let Err(e) = accounts::check_password(&text(PASS)) { return self.refuse(explain(&e), PASS) }
                if text(PASS) != text(AGAIN) { self.fields[AGAIN].text.clear(); return self.refuse(tr("Kedua kata sandi tidak sama.").into(), AGAIN) }
                self.go(Page::Look)
            }
            Page::Look => {
                let n = New { full: text(FULL).trim().into(), user: text(USER), password: text(PASS), host: text(HOST), autologin: self.auto, settings: self.settings.clone() };
                self.start(move |s| s.create(&n))
            }
            Page::Login | Page::Lock => {
                let Some(u) = self.users.get(self.sel).map(|u| u.name.clone()) else { return Out::Nothing };
                let p = text(PASS);
                self.start(move |s| s.check(&u, &p))
            }
        }
    }

    fn start(&mut self, f: impl FnOnce(&dyn System) -> Result<(), Error> + Send + 'static) -> Out {
        let (tx, rx) = channel();
        let sys = self.sys.clone();
        std::thread::spawn(move || { let _ = tx.send(f(&*sys)); });
        self.job = Some(rx);
        self.error.clear();
        Out::Draw
    }

    /// Waiting for the answer to a password or for a new account.
    pub fn working(&self) -> bool { self.job.is_some() }

    /// Called often; looks after the clock and after work that has finished.
    pub fn tick(&mut self) -> Out {
        if let Some(r) = self.job.as_ref().and_then(|j| j.try_recv().ok()) {
            self.job = None;
            return match (r, self.page) {
                (Ok(()), Page::Look) => Out::Enter(self.fields[USER].text.clone(), Some(self.settings.clone())),
                (Ok(()), Page::Lock) => Out::Unlock,
                (Ok(()), _) => Out::Enter(self.users[self.sel].name.clone(), None),
                (Err(e @ (Error::BadName | Error::NameTaken)), Page::Look) => { self.go(Page::Account); self.refuse(explain(&e), USER) }
                (Err(e), Page::Look) => { self.error = explain(&e); Out::Draw }
                (Err(e), _) => { self.fields[PASS].text.clear(); self.refuse(explain(&e), PASS) }
            };
        }
        let c = self.time();
        if c == self.clock || self.job.is_some() { return Out::Nothing }
        self.clock = c;
        // Somebody may have set the computer up from a serial console in the meantime.
        if STEPS.contains(&self.page) { let u = self.sys.users(); if !u.is_empty() { self.users = u; self.settings = self.sys.defaults(); self.go(Page::Login); return Out::Look(self.settings.clone()) } }
        Out::Draw
    }
    pub fn fail(&mut self, e: String) { self.error = e }
}
