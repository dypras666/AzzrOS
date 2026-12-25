// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! The "Users" page of the settings: who has an account, and adding, changing and removing them.
//! It has no rights of its own. The usual commands do the work, through sudo, with the password typed here.
use crate::{app::*, field::*, gate::explain, gfx::*};
use accounts::{Error, Store, User};
use std::cell::RefCell;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc::{channel, Receiver};

/// Where the account files and commands are, and whose desktop this is.
struct Place { etc: PathBuf, bin: PathBuf, uid: u32 }
thread_local!(static PLACE: RefCell<Place> = RefCell::new(Place { etc: "/etc".into(), bin: "/bin".into(), uid: unsafe { libc::getuid() } }));
/// For tests: use other files, commands and another user.
pub fn pretend(etc: PathBuf, bin: PathBuf, uid: u32) { PLACE.set(Place { etc, bin, uid }) }

#[derive(Clone, Copy, PartialEq)]
enum Ask { Add, Password, Remove, Role, Auto }
#[derive(Clone, Copy, PartialEq)]
enum Hit { Person(usize), Open(Ask), Field(usize), Tick, Yes, No }

const FULL: usize = 0;
const NAME: usize = 1;
const NEW: usize = 2;
const AGAIN: usize = 3;
const MINE: usize = 4;
const ROWS: usize = 4;

#[derive(Default)]
pub struct Users {
    list: Vec<User>, admins: Vec<bool>, me: String, auto: Option<String>, sel: usize, top: usize,
    ask: Option<Ask>, fields: [Field; 5], focus: usize, tick: bool, error: String, job: Option<Receiver<Result<(), Error>>>,
}

impl Users {
    pub fn reload(&mut self) {
        let keep = self.list.get(self.sel).map(|u| u.name.clone());
        let (s, uid) = PLACE.with_borrow(|p| (Store { etc: p.etc.clone(), keep: None }, p.uid));
        self.list = s.users();
        self.admins = self.list.iter().map(|u| s.is_admin(&u.name)).collect();
        self.me = s.by_uid(uid).map(|u| u.name).unwrap_or_default();
        self.auto = s.autologin();
        let keep = keep.unwrap_or_else(|| self.me.clone());
        self.sel = self.list.iter().position(|u| u.name == keep).unwrap_or(0);
        self.reveal();
    }
    fn reveal(&mut self) { self.top = self.top.clamp((self.sel + 1).saturating_sub(ROWS), self.sel) }
    fn i_am_admin(&self) -> bool { self.list.iter().zip(&self.admins).any(|(u, a)| *a && u.name == self.me) }
    fn chosen(&self) -> (&str, bool) { self.list.get(self.sel).map_or(("", false), |u| (&u.name, self.admins[self.sel])) }

    /// Texts and things to click, for painting and for the mouse alike.
    fn parts(&self, x: i32, w: i32) -> (Vec<(i32, i32, bool, String)>, Vec<(Rect, Hit)>) {
        let (mut texts, mut hits) = (vec![], vec![]);
        let wide = |s: &str| text_width(Face::Ui, 13.0, s) + 28;
        let (name, admin) = self.chosen();
        let mine = name == self.me;
        let Some(ask) = self.ask else {
            let shown = self.list.len().min(ROWS);
            for i in 0..shown { hits.push((rect(x, 64 + i as i32 * 44, w, 40), Hit::Person(self.top + i))) }
            let mut y = 64 + shown as i32 * 44 + 12;
            let mut bx = x;
            let mut buttons = vec![];
            if self.i_am_admin() { buttons.push((tr("Akun Baru"), Ask::Add)) }
            if self.i_am_admin() || mine { buttons.push((tr("Ganti Kata Sandi"), Ask::Password)) }
            if self.i_am_admin() && !mine { buttons.push((tr("Hapus"), Ask::Remove)) }
            for (s, a) in buttons {
                if bx > x && bx + wide(s) > x + w { bx = x; y += 42 }
                hits.push((rect(bx, y, wide(s), 32), Hit::Open(a)));
                bx += wide(s) + 10;
            }
            y += 50;
            if self.i_am_admin() { hits.push((rect(x, y, w, 20), Hit::Open(Ask::Role))); hits.push((rect(x, y + 30, w, 38), Hit::Open(Ask::Auto))) }
            else { texts.push((x, y - if mine { 0 } else { 42 }, false, tr("Hanya admin yang bisa mengelola akun lain.").into())) }
            return (texts, hits);
        };
        let half = (w - 12) / 2;
        let mut y = 62;
        let title = match ask {
            Ask::Add => tr("Akun Baru").to_string(), Ask::Password => trf("Kata sandi baru untuk {}", name), Ask::Remove => trf("Hapus akun {}?", name),
            Ask::Role if admin => trf("Cabut hak admin dari {}?", name), Ask::Role => trf("Jadikan {} admin?", name),
            Ask::Auto if self.auto.as_deref() == Some(name) => trf("Minta kata sandi {} saat komputer dinyalakan?", name), Ask::Auto => trf("Masuk sebagai {} tanpa kata sandi saat komputer dinyalakan?", name),
        };
        let (a, b) = two_lines(Face::Bold, 15.0, &title, w);
        for s in [a, b] { if !s.is_empty() { texts.push((x, y, true, s)); y += 22 } }
        y += 10;
        let mut row = |y: &mut i32, cells: &[(String, usize)]| {
            for (i, (s, f)) in cells.iter().enumerate() {
                let cw = if cells.len() == 2 { half } else { w };
                let cx = x + i as i32 * (half + 12);
                texts.push((cx, *y, false, ellipsize(Face::Ui, 13.0, s, cw)));
                hits.push((rect(cx, *y + 20, cw, 32), Hit::Field(*f)));
            }
            *y += 62;
        };
        let proof = [(trf("Kata sandi {}", &self.me), MINE)];
        let pair = [(tr("Kata sandi baru").to_string(), NEW), (tr("Ulangi kata sandi").to_string(), AGAIN)];
        match ask {
            Ask::Add => { row(&mut y, &[(tr("Nama lengkap").into(), FULL), (tr("Nama pengguna").into(), NAME)]); row(&mut y, &pair) }
            Ask::Password if mine => { row(&mut y, &[(tr("Kata sandi sekarang").into(), MINE)]); row(&mut y, &pair) }
            Ask::Password => row(&mut y, &pair),
            _ => {}
        }
        if matches!(ask, Ask::Add | Ask::Remove) { y += 2; hits.push((rect(x, y, w, 20), Hit::Tick)); y += 32 }
        if !(ask == Ask::Password && mine) {
            texts.push((x, y, false, ellipsize(Face::Ui, 13.0, &proof[0].0, w)));
            hits.push((rect(x, y + 20, w, 32), Hit::Field(MINE)));
            y += 62;
        }
        y += 40; // room for a message
        let yes = match ask { Ask::Add => tr("Buat"), Ask::Remove => tr("Hapus"), _ => tr("Simpan") };
        hits.push((rect(x, y, wide(yes).max(96), 34), Hit::Yes));
        hits.push((rect(x + wide(yes).max(96) + 10, y, wide(tr("Batal")).max(96), 34), Hit::No));
        (texts, hits)
    }

    pub fn draw(&self, c: &mut Canvas, x: i32) {
        let t = theme();
        let w = c.w - x - 28;
        let (texts, hits) = self.parts(x, w);
        for (x, y, title, s) in texts { if title { c.text(x, y, Face::Bold, 15.0, t.text, &s) } else { c.text(x, y, Face::Ui, 13.0, t.dim, &s) }; }
        let (name, admin) = self.chosen();
        for (r, h) in hits {
            match h {
                Hit::Person(i) => {
                    let (u, on) = (&self.list[i], i == self.sel);
                    let (fg, dim) = if on { (0xffffffff, 0xd0ffffff) } else { (t.text, t.dim) };
                    c.rrect(r, 7, if on { t.accent } else { t.panel });
                    let role = if self.admins[i] { tr("Admin") } else { "" };
                    let rw = text_width(Face::Ui, 13.0, role);
                    let lw = text_width(Face::Ui, 14.0, u.label()).min(r.w - rw - 40);
                    c.text_in(rect(r.x + 14, r.y, lw, r.h), Face::Ui, 14.0, fg, u.label());
                    if !u.full.is_empty() { c.text_in(rect(r.x + 24 + lw, r.y, (r.w - lw - rw - 50).max(0), r.h), Face::Ui, 13.0, dim, &u.name) }
                    c.text_in(rect(r.right() - rw - 14, r.y, rw + 2, r.h), Face::Ui, 13.0, dim, role);
                }
                Hit::Open(Ask::Role) => check_box(c, r, admin, tr("Admin")),
                Hit::Open(Ask::Auto) => check_box(c, r, self.auto.as_deref() == Some(name), tr("Masuk tanpa kata sandi saat komputer dinyalakan")),
                Hit::Open(a) => button(c, r, match a { Ask::Add => tr("Akun Baru"), Ask::Password => tr("Ganti Kata Sandi"), _ => tr("Hapus") }, false),
                Hit::Field(i) => self.fields[i].draw(c, r, self.focus == i && self.job.is_none()),
                Hit::Tick => check_box(c, r, self.tick, if self.ask == Some(Ask::Add) { tr("Admin") } else { tr("Hapus juga semua berkasnya") }),
                Hit::Yes => {
                    button(c, r, if self.job.is_some() { "…" } else { match self.ask { Some(Ask::Add) => tr("Buat"), Some(Ask::Remove) => tr("Hapus"), _ => tr("Simpan") } }, self.job.is_none());
                    let (a, b) = two_lines(Face::Ui, 13.0, &self.error, w);
                    for (i, s) in [a, b].iter().enumerate() { c.text_in(rect(x, r.y - 42 + 18 * i as i32, w, 18), Face::Ui, 13.0, if t.dark { 0xffff7b80 } else { 0xffc4343a }, s) }
                }
                Hit::No => button(c, r, tr("Batal"), false),
            }
        }
    }

    fn open(&mut self, a: Ask) {
        self.fields = [Field::default(), Field::default(), Field::secret(), Field::secret(), Field::secret()];
        self.tick = false;
        self.error.clear();
        self.ask = Some(a);
        self.focus = self.order().first().copied().unwrap_or(MINE);
    }
    /// The fields of the open form, in order.
    fn order(&self) -> Vec<usize> { self.parts(0, 400).1.into_iter().filter_map(|h| if let Hit::Field(i) = h.1 { Some(i) } else { None }).collect() }

    pub fn click(&mut self, px: i32, py: i32, x: i32, w: i32) -> bool {
        if self.job.is_some() { return false }
        let Some((_, h)) = self.parts(x, w).1.into_iter().find(|(r, _)| r.contains(px, py)) else { return false };
        match h {
            Hit::Person(i) => self.sel = i,
            Hit::Open(a) => self.open(a),
            Hit::Field(i) => self.focus = i,
            Hit::Tick => self.tick = !self.tick,
            Hit::Yes => self.submit(),
            Hit::No => self.ask = None,
        }
        true
    }

    pub fn key(&mut self, key: Key, mods: Mods) -> bool {
        if self.job.is_some() { return false }
        if self.ask.is_none() {
            match key { Key::Up => self.sel = self.sel.saturating_sub(1), Key::Down => self.sel = (self.sel + 1).min(self.list.len().saturating_sub(1)), _ => return false }
            self.reveal();
            return true;
        }
        let order = self.order();
        let at = order.iter().position(|i| *i == self.focus).unwrap_or(0);
        match key {
            Key::Esc => self.ask = None,
            Key::Enter if at + 1 == order.len() => self.submit(),
            Key::Enter | Key::Tab | Key::Down if !mods.shift => self.focus = order[(at + 1) % order.len()],
            Key::Tab | Key::Up => self.focus = order[(at + order.len() - 1) % order.len()],
            k => {
                let k = if let (NAME, Key::Char(c)) = (self.focus, k) { Key::Char(c.to_ascii_lowercase()) } else { k };
                let follows = self.fields[NAME].text == accounts::suggest(&self.fields[FULL].text);
                if !self.fields[self.focus].key(k, mods) { return false }
                if self.focus == FULL && follows { self.fields[NAME].text = accounts::suggest(&self.fields[FULL].text) }
                self.error.clear();
            }
        }
        true
    }

    fn submit(&mut self) {
        let Some(ask) = self.ask else { return };
        let f = |i: usize| self.fields[i].text.clone();
        let (name, admin) = self.chosen();
        let name = name.to_string();
        let own = name == self.me;
        let fresh = matches!(ask, Ask::Add | Ask::Password);
        let wrong = match ask { Ask::Add => accounts::check_full(&f(FULL)).map_err(|e| (e, FULL)).and_then(|_| accounts::check_name(&f(NAME)).map_err(|e| (e, NAME))), _ => Ok(()) }
            .and_then(|_| if fresh { accounts::check_password(&f(NEW)).map_err(|e| (e, NEW)) } else { Ok(()) });
        if let Err((e, i)) = wrong { self.error = explain(&e); self.focus = i; return }
        if fresh && f(NEW) != f(AGAIN) { self.error = tr("Kedua kata sandi tidak sama.").into(); self.focus = AGAIN; self.fields[AGAIN].text.clear(); return }
        let mut args: Vec<String> = if ask == Ask::Password && own { vec!["passwd".into()] } else { vec!["sudo".into(), "-S".into()] };
        let mut more = |a: &[&str]| args.extend(a.iter().map(|s| s.to_string()));
        match ask {
            Ask::Add => { more(&["useradd", "-P", "-c", f(FULL).trim()]); if self.tick { more(&["-G", accounts::ADMINS]) } more(&[&f(NAME)]) }
            Ask::Password => if !own { more(&["passwd", &name]) },
            Ask::Remove => { more(&["userdel"]); if self.tick { more(&["-r"]) } more(&[&name]) }
            Ask::Role => more(&["usermod", if admin { "-rG" } else { "-aG" }, accounts::ADMINS, &name]),
            Ask::Auto => more(&["usermod", "--autologin", if self.auto.as_deref() == Some(&name) { "no" } else { "yes" }, &name]),
        }
        let input = if fresh { format!("{}\n{}\n", f(MINE), f(NEW)) } else { format!("{}\n", f(MINE)) };
        let bin = PLACE.with_borrow(|p| p.bin.clone());
        let (tx, rx) = channel();
        std::thread::spawn(move || { let _ = tx.send(run(Command::new(bin.join(&args[0])).args(&args[1..]), &input)); });
        self.job = Some(rx);
        self.error.clear();
    }

    /// Take up the answer of a command; true if there was one.
    pub fn poll(&mut self) -> bool {
        let Some(r) = self.job.as_ref().and_then(|j| j.try_recv().ok()) else { return false };
        self.job = None;
        match r {
            Ok(()) => self.ask = None,
            Err(e) => {
                self.error = explain(&e);
                if e == Error::WrongPassword { self.fields[MINE].text.clear(); self.focus = MINE }
                if e == Error::NameTaken { self.focus = NAME }
            }
        }
        self.reload();
        true
    }
}

/// Run a command with this as its input, and recognise what it says when it refuses.
pub fn run(c: &mut Command, input: &str) -> Result<(), Error> {
    let mut p = c.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn()?;
    // A command that refuses at once does not read this.
    if let Some(mut i) = p.stdin.take() { let _ = i.write_all(input.as_bytes()); }
    let o = p.wait_with_output()?;
    if o.status.success() { Ok(()) } else { Err(Error::parse(&String::from_utf8_lossy(&o.stderr))) }
}
