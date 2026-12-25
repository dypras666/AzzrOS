// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! Other computers: opening their folders and screens, and letting them use this one.
use super::{remote::Remote, settings::addresses};
use crate::{app::*, field::*, gfx::*, icons, job::*, sharing::*, wire::Start};
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind { Files, Windows, Mac }
const KINDS: [(Kind, &str); 3] = [(Kind::Files, "files"), (Kind::Windows, "windows"), (Kind::Mac, "mac")];
#[derive(Clone, PartialEq, Debug)]
struct Visit { kind: Kind, address: String, user: String }
#[derive(Clone, Copy, PartialEq)]
enum Hit { Field(usize), Go(Kind), Row(usize), Switch(usize), NewPassword(usize) }

const PAGES: [&str; 2] = ["Sambungkan", "Bagikan"];
const SIDE: i32 = 176;
const X: i32 = SIDE + 28;
const ROW: i32 = 36;
const ROWS: i32 = 284;
const ADDRESS: usize = 0;
const USER: usize = 1;
const PASSWORD: usize = 2;
const MOST_VISITS: usize = 8;
const RED: Color = 0xffd9484d;

/// What was typed as an address: the computer, the share if it was named, and the user.
fn parse(s: &str) -> (String, Option<String>, Option<String>) {
    let s = s.trim().replace('\\', "/");
    let s = s.split_once("://").map_or(s.as_str(), |x| x.1).trim_start_matches('/');
    let (host, path) = s.split_once('/').unwrap_or((s, ""));
    let (user, host) = host.rsplit_once('@').map_or((None, host), |(u, h)| (Some(u.to_string()), h));
    let share = path.split('/').next().filter(|p| !p.is_empty()).map(|p| p.replace("%20", " "));
    (host.trim().into(), share, user)
}

fn file() -> PathBuf { home().join(".config/network.conf") }
fn read_visits(text: &str) -> Vec<Visit> {
    text.lines().filter_map(|l| {
        let mut w = l.split('\t');
        let k = w.next()?;
        Some(Visit { kind: KINDS.iter().find(|x| x.1 == k)?.0, address: w.next()?.into(), user: w.next()?.into() })
    }).take(MOST_VISITS).collect()
}
fn write_visits(v: &[Visit]) -> String { v.iter().map(|v| format!("{}\t{}\t{}\n", KINDS.iter().find(|k| k.0 == v.kind).map_or("", |k| k.1), v.address, v.user)).collect() }

enum Answer { Shares(String, Said), Mounted(Said) }

pub struct Network {
    page: usize, w: i32, h: i32, scroll: i32, fields: [Field; 3], focus: usize, visits: Vec<Visit>,
    /// The computer whose shares are listed, and their names and notes.
    shares: Option<(String, Vec<(String, String)>)>,
    job: Option<Job<Answer>>, error: String,
    sharing: Sharing, status: [String; 2], address: String,
}

impl Network {
    pub fn new() -> Self {
        let mut n = Network { page: 0, w: 0, h: 0, scroll: 0, fields: [Field::default(), Field::default(), Field::secret()], focus: 0, visits: read_visits(&std::fs::read_to_string(file()).unwrap_or_default()),
                              shares: None, job: None, error: String::new(), sharing: Sharing::load(), status: Default::default(), address: String::new() };
        n.look();
        n
    }
    /// What the servers report, and where they can be reached.
    fn look(&mut self) -> bool {
        let status = [FILES_STATUS, SCREEN_STATUS].map(|f| std::fs::read_to_string(f).unwrap_or_default().trim().to_string());
        let address = addresses().into_iter().next().map_or(String::new(), |a| a.1);
        let changed = status != self.status || address != self.address;
        (self.status, self.address) = (status, address);
        changed
    }
    fn on(&self, i: usize) -> bool { if i == 0 { self.sharing.files } else { self.sharing.screen } }

    fn rows(&self) -> usize { self.shares.as_ref().map_or(self.visits.len(), |s| s.1.len()) }
    fn card(&self, i: usize) -> Rect {
        let h = |i: usize| match (self.on(i), i) { (false, _) => 86, (true, 0) => 184, _ => 140 };
        rect(X, 56 - self.scroll + if i == 1 { h(0) + 12 } else { 0 }, self.w - X - 28, h(i))
    }
    fn height(&self) -> i32 { if self.page == 0 { ROWS + self.rows() as i32 * ROW + 16 } else { self.card(1).bottom() + self.scroll + 16 } }
    fn clamp(&mut self) { self.scroll = self.scroll.clamp(0, (self.height() - self.h).max(0)) }

    fn hits(&self) -> Vec<(Rect, Hit)> {
        let w = self.w - X - 28;
        let wide = |s: &str| text_width(Face::Ui, 13.0, s) + 28;
        let mut v = vec![];
        if self.page == 0 {
            let (y, half) = (-self.scroll, (w - 12) / 2);
            v.push((rect(X, y + 72, w, 32), Hit::Field(ADDRESS)));
            v.push((rect(X, y + 130, half, 32), Hit::Field(USER)));
            v.push((rect(X + half + 12, y + 130, half, 32), Hit::Field(PASSWORD)));
            let mut x = X;
            for (s, k) in [("Buka Berkas", Kind::Files), ("Layar Windows", Kind::Windows), ("Layar Mac", Kind::Mac)] { v.push((rect(x, y + 176, wide(tr(s)), 34), Hit::Go(k))); x += wide(tr(s)) + 10 }
            for i in 0..self.rows() { v.push((rect(X, y + ROWS + i as i32 * ROW, w, ROW - 2), Hit::Row(i))) }
        } else {
            for i in 0..2 {
                let c = self.card(i);
                v.push((rect(c.right() - 54, c.y + 12, 40, 22), Hit::Switch(i)));
                if self.on(i) { let n = wide(tr("Ganti Kata Sandi")) - 8; v.push((rect(c.right() - n - 14, c.bottom() - 34, n, 24), Hit::NewPassword(i))) }
            }
        }
        v
    }

    fn remember(&mut self, kind: Kind, address: String, cx: &mut Cx) {
        let v = Visit { kind, address, user: self.fields[USER].text.trim().into() };
        self.visits.retain(|o| *o != v);
        self.visits.insert(0, v);
        self.visits.truncate(MOST_VISITS);
        if let Err(e) = write_atomic(&file(), write_visits(&self.visits).as_bytes()) { cx.toast(trf("Gagal: {}", e)) }
    }

    fn go(&mut self, kind: Kind, cx: &mut Cx) {
        if self.job.is_some() { return }
        self.error.clear();
        let (host, share, user) = parse(&self.fields[ADDRESS].text);
        if let Some(u) = user { self.fields[USER].text = u; self.fields[ADDRESS].text = share.as_ref().map_or(host.clone(), |s| format!("{host}/{s}")) }
        if host.is_empty() { self.focus = ADDRESS; self.error = tr("Isi alamat komputernya dulu.").into(); return }
        let (user, password) = (self.fields[USER].text.trim().to_string(), self.fields[PASSWORD].text.clone());
        match (kind, share) {
            (Kind::Files, Some(s)) => self.mount(host, s),
            (Kind::Files, None) => {
                self.shares = None;
                self.job = Some(Job::start(move || { let s = smb(&["list", &host, "-u", &user], &password); Answer::Shares(host, s) }));
            }
            _ => {
                if kind == Kind::Windows && (user.is_empty() || password.is_empty()) { self.focus = if user.is_empty() { USER } else { PASSWORD }; self.error = tr("Windows meminta nama pengguna dan kata sandi.").into(); return }
                self.remember(kind, host.clone(), cx);
                cx.actions.push(Action::Show(AppKind::Remote, Box::new(Remote::new(Start { windows: kind == Kind::Windows, host, user, password, ..Default::default() }))));
            }
        }
    }
    fn mount(&mut self, host: String, share: String) {
        let (user, password) = (self.fields[USER].text.trim().to_string(), self.fields[PASSWORD].text.clone());
        self.error.clear();
        self.job = Some(Job::start(move || Answer::Mounted(smb(&["mount", &format!("//{host}/{share}"), "-u", &user], &password))));
    }
    fn answered(&mut self, a: Answer, cx: &mut Cx) {
        let s = match &a { Answer::Shares(_, s) | Answer::Mounted(s) => s };
        self.error = match s.code {
            0 => String::new(),
            10 if self.fields[USER].text.is_empty() => tr("Komputer itu meminta nama pengguna dan kata sandi.").into(),
            10 => tr("Nama pengguna atau kata sandi ditolak.").into(),
            11 => tr("Komputer itu tidak bisa dihubungi. Pastikan menyala dan berbagi berkasnya aktif.").into(),
            12 => tr("Folder itu tidak ada di sana.").into(),
            _ => trf("Gagal: {}", s.err.trim_start_matches("smb: ")),
        };
        if s.code != 0 { return }
        match a {
            Answer::Shares(host, s) => {
                // Names that end in $ are meant for administrators.
                let list: Vec<_> = s.out.lines().map(|l| l.split_once('\t').unwrap_or((l, ""))).filter(|l| !l.0.ends_with('$')).map(|(n, t)| (n.to_string(), t.to_string())).collect();
                if list.is_empty() { self.error = tr("Komputer itu tidak membagikan folder apa pun.").into() }
                self.scroll = 0;
                self.shares = Some((host, list));
            }
            Answer::Mounted(s) => {
                let path = PathBuf::from(s.out);
                let mut end = path.components().rev().map(|c| c.as_os_str().to_string_lossy().into_owned());
                if let (Some(share), Some(host)) = (end.next(), end.next()) { self.remember(Kind::Files, format!("{host}/{share}"), cx) }
                cx.actions.push(Action::Open(AppKind::Files, Some(path)));
            }
        }
    }
    fn row(&mut self, i: usize, cx: &mut Cx) {
        if self.job.is_some() { return }
        if let Some((host, list)) = &self.shares { if let Some(s) = list.get(i) { let (h, s) = (host.clone(), s.0.clone()); self.mount(h, s) } return }
        let Some(v) = self.visits.get(i).cloned() else { return };
        // Passwords are not kept.
        if self.fields[ADDRESS].text != v.address || self.fields[USER].text != v.user { self.fields[PASSWORD].text.clear() }
        (self.fields[ADDRESS].text, self.fields[USER].text) = (v.address, v.user);
        self.error.clear();
        if self.fields[PASSWORD].text.is_empty() && !(v.kind == Kind::Files && self.fields[USER].text.is_empty()) { self.focus = PASSWORD } else { self.go(v.kind, cx) }
    }

    fn change(&mut self, h: Hit, cx: &mut Cx) {
        let s = &mut self.sharing;
        match h {
            Hit::Switch(0) => s.files = !s.files,
            Hit::Switch(_) => s.screen = !s.screen,
            Hit::NewPassword(0) => s.files_password = new_password(),
            _ => s.screen_password = new_password(),
        }
        for p in [&mut s.files_password, &mut s.screen_password] { if p.is_empty() { *p = new_password() } }
        let r = if s.files { std::fs::create_dir_all(home().join(FOLDER)) } else { Ok(()) };
        if let Err(e) = r.and_then(|_| s.save()) { cx.toast(trf("Gagal: {}", e)); self.sharing = Sharing::load() }
        self.clamp();
    }

    fn draw_connect(&self, c: &mut Canvas) {
        let t = theme();
        let (y, w) = (-self.scroll, c.w - X - 28);
        let half = (w - 12) / 2;
        for (x, dy, s) in [(X, 52, "Alamat komputer"), (X, 110, "Nama pengguna"), (X + half + 12, 110, "Kata sandi")] { c.text(x, y + dy, Face::Ui, 13.0, t.dim, tr(s)); }
        let (text, col) = if self.job.is_some() { (tr("Menghubungkan…"), t.dim) } else if !self.error.is_empty() { (self.error.as_str(), RED) } else { (tr("Contoh: 192.168.1.10, atau nama komputernya."), t.dim) };
        let (a, b) = two_lines(Face::Ui, 13.0, text, w);
        for (i, s) in [a, b].iter().enumerate() { c.text(X, y + 219 + i as i32 * 18, Face::Ui, 13.0, col, s); }
        if self.rows() > 0 {
            let s = self.shares.as_ref().map_or(tr("Terakhir dibuka").to_string(), |s| trf("Folder di {}", &s.0));
            c.text_in(rect(X, y + ROWS - 26, w, 20), Face::Bold, 13.0, t.text, &s);
        }
        for (r, h) in self.hits() {
            match h {
                Hit::Field(i) => self.fields[i].draw(c, r, self.focus == i),
                Hit::Go(k) => button(c, r, tr(match k { Kind::Files => "Buka Berkas", Kind::Windows => "Layar Windows", Kind::Mac => "Layar Mac" }), k == Kind::Files),
                Hit::Row(i) => {
                    c.rrect(r, 7, t.panel);
                    let (name, note, kind) = match &self.shares { Some(s) => (s.1[i].0.as_str(), s.1[i].1.as_str(), Kind::Files), None => (self.visits[i].address.as_str(), self.visits[i].user.as_str(), self.visits[i].kind) };
                    if kind == Kind::Files { icons::folder(c, r.x + 11, r.y + 8, 18) } else { icons::screen(c, r.x + 11, r.y + 8, 18) }
                    c.text_in(rect(r.x + 40, r.y, r.w * 3 / 5 - 44, r.h), Face::Ui, 13.0, t.text, &ellipsize(Face::Ui, 13.0, name, r.w * 3 / 5 - 50));
                    c.text_in(rect(r.x + r.w * 3 / 5, r.y, r.w * 2 / 5 - 12, r.h), Face::Ui, 13.0, t.dim, &ellipsize(Face::Ui, 13.0, note, r.w * 2 / 5 - 16));
                }
                _ => {}
            }
        }
    }

    fn draw_share(&self, c: &mut Canvas) {
        let t = theme();
        let user = std::env::var("USER").unwrap_or_default();
        let ip = if self.address.is_empty() { "?" } else { &self.address };
        for i in 0..2 {
            let r = self.card(i);
            c.rrect(r, 10, t.panel);
            let (on, live) = (self.on(i), self.status[i] == "on");
            c.text(r.x + 14, r.y + 13, Face::Bold, 14.0, t.text, if i == 0 { tr("Folder Publik") } else { tr("Layar ini") });
            let problem = self.status[i].strip_prefix("error").filter(|_| on);
            let text = match problem {
                Some(e) => trf("Gagal: {}", e.trim()),
                None if on && !live => tr("Menyiapkan…").into(),
                None if on && self.address.is_empty() => tr("Belum tersambung. Colokkan kabel LAN.").into(),
                None if i == 0 => tr("Windows dan Mac bisa membuka folder ini, mengambil dan menaruh berkas di dalamnya.").into(),
                None => tr("Bisa dilihat dan dipakai lewat VNC. Tidak dienkripsi, jadi pakai di jaringan sendiri saja.").into(),
            };
            let (a, b) = two_lines(Face::Ui, 13.0, &text, r.w - 28);
            for (n, s) in [a, b].iter().enumerate() { c.text(r.x + 14, r.y + 41 + n as i32 * 18, Face::Ui, 13.0, if problem.is_some() { RED } else { t.dim }, s); }
            if !on { continue }
            let password = if i == 0 { &self.sharing.files_password } else { &self.sharing.screen_password };
            let mut lines = if i == 0 { vec![("Windows", format!("\\\\{ip}\\{FOLDER}")), ("Mac", format!("smb://{ip}/{FOLDER}")), (tr("Nama pengguna"), user.clone())] } else { vec![(tr("Alamat"), format!("vnc://{ip}"))] };
            lines.push((tr("Kata sandi"), password.clone()));
            for (n, (label, value)) in lines.iter().enumerate() {
                let y = r.y + 86 + n as i32 * 22;
                c.text_in(rect(r.x + 14, y, 128, 22), Face::Ui, 13.0, t.dim, label);
                c.text_in(rect(r.x + 144, y, r.w - 150, 22), Face::Mono, 13.0, t.text, value);
            }
        }
        for (r, h) in self.hits() {
            match h {
                Hit::Switch(i) => {
                    let on = self.on(i);
                    c.rrect(r, 11, if on { t.accent } else { t.line });
                    c.circle(if on { r.right() - 11 } else { r.x + 11 } as f32, r.y as f32 + 11.0, 8.5, 0xffffffff);
                }
                Hit::NewPassword(_) => button(c, r, tr("Ganti Kata Sandi"), false),
                _ => {}
            }
        }
    }
}

impl App for Network {
    fn title(&self) -> String { tr("Jaringan").into() }
    fn draw(&mut self, c: &mut Canvas) {
        let t = theme();
        c.text(X, 18 - self.scroll, Face::Bold, 19.0, t.text, tr(PAGES[self.page]));
        if self.page == 0 { self.draw_connect(c) } else { self.draw_share(c) }
        c.fill(rect(0, 0, SIDE, c.h), t.panel);
        c.fill(rect(SIDE, 0, 1, c.h), t.line);
        for (i, p) in PAGES.iter().enumerate() {
            let r = rect(10, 12 + i as i32 * 34, SIDE - 20, 30);
            let on = i == self.page;
            if on { c.rrect(r, 7, t.accent) }
            c.text_in(rect(r.x + 12, r.y, r.w - 16, r.h), Face::Ui, 13.0, if on { 0xffffffff } else { t.text }, tr(p));
        }
    }
    fn event(&mut self, e: Event, cx: &mut Cx) -> bool {
        match e {
            Event::Down { x, y, .. } if x < SIDE => {
                let i = (y - 12).div_euclid(34);
                if (0..PAGES.len() as i32).contains(&i) { (self.page, self.scroll) = (i as usize, 0); self.look(); }
            }
            Event::Down { x, y, .. } => match self.hits().into_iter().find(|h| h.0.contains(x, y)).map(|h| h.1) {
                Some(Hit::Field(i)) => self.focus = i,
                Some(Hit::Go(k)) => self.go(k, cx),
                Some(Hit::Row(i)) => self.row(i, cx),
                Some(h) => self.change(h, cx),
                None => return false,
            },
            Event::Wheel { dy, .. } => { self.scroll -= dy * 40; self.clamp() }
            Event::Key { key, mods } if self.page == 0 => match key {
                Key::Tab => self.focus = (self.focus + if mods.shift { 2 } else { 1 }) % 3,
                Key::Down => self.focus = (self.focus + 1).min(2),
                Key::Up => self.focus = self.focus.saturating_sub(1),
                Key::Enter => self.go(Kind::Files, cx),
                Key::Esc if self.shares.is_some() => self.shares = None,
                k => { if !self.fields[self.focus].key(k, mods) { return false } if self.focus == ADDRESS { self.shares = None; self.clamp() } self.error.clear() }
            },
            _ => return false,
        }
        true
    }
    fn resized(&mut self, w: i32, h: i32) { (self.w, self.h) = (w, h); self.clamp() }
    fn tick(&mut self) -> bool { self.page == 1 && self.look() }
    fn fd(&self) -> Option<i32> { self.job.as_ref().and_then(|j| j.fd()) }
    fn readable(&mut self, cx: &mut Cx) -> bool {
        let Some(a) = self.job.as_ref().and_then(|j| j.take()) else { return false };
        self.job = None;
        self.answered(a, cx);
        self.clamp();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn addresses_in_every_form() {
        let s = |h: &str, s: Option<&str>, u: Option<&str>| (h.to_string(), s.map(String::from), u.map(String::from));
        assert_eq!(parse(" 192.168.1.10 "), s("192.168.1.10", None, None));
        assert_eq!(parse(r"\\PC-BUDI\Foto Lama\2024"), s("PC-BUDI", Some("Foto Lama"), None));
        assert_eq!(parse("smb://budi@mac.local/Foto%20Lama/"), s("mac.local", Some("Foto Lama"), Some("budi")));
        assert_eq!(parse("vnc://10.0.0.2:5901"), s("10.0.0.2:5901", None, None));
        assert_eq!(parse("//pc/"), s("pc", None, None));
        assert_eq!(parse(""), s("", None, None));
    }
    #[test]
    fn visits_survive_the_file() {
        let v = vec![Visit { kind: Kind::Files, address: "pc/Foto Lama".into(), user: "budi".into() }, Visit { kind: Kind::Mac, address: "mac".into(), user: "".into() }];
        assert_eq!(read_visits(&(write_visits(&v) + "nonsense\nwindows\n")), v);
    }
}
