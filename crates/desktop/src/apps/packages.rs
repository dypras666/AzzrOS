// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! Installs a package that was opened, and lists the installed ones so that they can be removed.
//! It has no rights of its own: `dpkg` does the work, and lets in only what the App Store has approved.
use crate::{app::*, gate, gfx::*, icons, programs, siger};
use deb::{Control, Problem, System};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::thread::JoinHandle;
use std::time::Instant;

enum Job { Install(String, JoinHandle<Result<(), Refusal>>), Remove(String, JoinHandle<Result<(), Refusal>>) }
/// Why nothing happened: the package is not in the App Store, or something else, in words.
enum Refusal { Unapproved, Other(String) }

pub struct Packages {
    /// The package that was opened, and what it says about itself.
    offer: Option<(PathBuf, Control, bool)>, error: Option<String>,
    /// It is not in the App Store, but could be sent there.
    unknown: bool, list: Vec<Control>, asked: Option<usize>, job: Option<Job>, /** When it began, and how much of the siger shines meanwhile. */ since: Instant, shine: usize, scroll: i32, w: i32, h: i32,
}

const ROW: i32 = 58;
const STORE: &str = "app-store";

fn system() -> System { System::new(programs::root(), env!("CARGO_PKG_VERSION")) }

fn explain(p: &Problem) -> String {
    match p {
        Problem::Io(e) => trf("Paket ini tidak bisa dipakai: {}", e),
        Problem::Architecture(a) => trf("Paket ini dibuat untuk prosesor {}.", a),
        Problem::Needs(d) => trf("Paket ini membutuhkan {}, yang tidak ada di SigerOS.", d),
        Problem::Taken { path, .. } => trf("Paket ini ingin mengganti berkas milik yang lain: /{}", path),
        Problem::NeededBy(p) => trf("Masih dibutuhkan oleh {}.", p),
        Problem::NotInstalled(p) => trf("{} tidak terpasang.", p),
    }
}

/// Run `dpkg` and make sense of what it says when it refuses.
fn dpkg(how: &str, what: &std::ffi::OsStr) -> Result<(), Refusal> {
    let o = Command::new(programs::root().join("bin/dpkg")).arg(how).arg(what).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).output().map_err(|e| Refusal::Other(e.to_string()))?;
    if o.status.success() { return Ok(()) }
    let e = String::from_utf8_lossy(&o.stderr).trim().to_string();
    if e.ends_with(deb::UNAPPROVED) { return Err(Refusal::Unapproved) }
    // "dpkg: /home/sari/x.deb: what is wrong"
    let e = e.trim_start_matches("dpkg: ").trim_start_matches(&*what.to_string_lossy()).trim_start_matches(": ").to_string();
    Err(Refusal::Other(match accounts::Error::parse(&e) { accounts::Error::Other(e) => explain(&Problem::parse(&e)), known => gate::explain(&known) }))
}

impl Packages {
    pub fn new(path: Option<PathBuf>) -> Self {
        let mut p = Packages { offer: None, error: None, unknown: false, list: system().installed(), asked: None, job: None, since: Instant::now(), shine: 0, scroll: 0, w: 520, h: 400 };
        if let Some(f) = path {
            match deb::info(&f) {
                Ok((c, scripts)) => { if let Err(e) = system().check(&c) { p.error = Some(explain(&e)) } p.offer = Some((f, c, scripts)) }
                Err(e) => p.error = Some(explain(&Problem::Io(e))),
            }
        }
        p
    }
    fn buttons(&self) -> (Rect, Rect) { (rect(self.w - 252, self.h - 48, 108, 32), rect(self.w - 132, self.h - 48, 112, 32)) }
    fn row(&self, i: usize) -> Rect { rect(12, 12 + i as i32 * ROW - self.scroll, self.w - 24, ROW - 6) }
    fn row_button(&self, i: usize) -> Rect { let r = self.row(i); rect(r.right() - 112, r.y + 11, 100, 30) }
    fn install(&mut self) {
        if self.job.is_some() || self.error.is_some() { return }
        if let Some((f, c, _)) = &self.offer { let f = f.clone(); (self.since, self.shine) = (Instant::now(), 0); self.job = Some(Job::Install(c.name().into(), std::thread::spawn(move || dpkg("-i", f.as_os_str())))) }
    }
    /// Hand the package to the App Store's window, which can send it in.
    fn send(&mut self, cx: &mut Cx) {
        if let (Some(k), Some((f, ..))) = (programs::with_id(STORE), &self.offer) { cx.actions.push(Action::Open(k, Some(f.clone()))); cx.close() }
    }
    fn remove(&mut self, i: usize) {
        if self.job.is_some() { return }
        // The first click asks, the second one does it.
        if self.asked != Some(i) { self.asked = Some(i); return }
        self.asked = None;
        if let Some(c) = self.list.get(i) { let n = c.name().to_string(); self.job = Some(Job::Remove(n.clone(), std::thread::spawn(move || dpkg("-r", n.as_ref())))) }
    }
    fn finish(&mut self, cx: &mut Cx) -> bool {
        if !self.job.as_ref().is_some_and(|j| match j { Job::Install(_, j) | Job::Remove(_, j) => j.is_finished() }) { return false }
        match self.job.take() {
            Some(Job::Install(n, j)) => match j.join() {
                Ok(Ok(())) => { cx.toast(trf("{} sudah terpasang.", n)); self.offer = None }
                Ok(Err(Refusal::Unapproved)) => { self.error = Some(tr("Program ini belum ada di App Store. Semua program harus dikirim ke sana dulu.").into()); self.unknown = programs::with_id(STORE).is_some() }
                Ok(Err(Refusal::Other(e))) => self.error = Some(e),
                Err(_) => {}
            },
            Some(Job::Remove(n, j)) => match j.join() { Ok(Ok(())) => cx.toast(trf("{} sudah dihapus.", n)), Ok(Err(Refusal::Other(e))) => cx.toast(e), _ => {} },
            None => {}
        }
        self.list = system().installed();
        self.scroll = 0;
        true
    }
}

impl App for Packages {
    fn title(&self) -> String { if self.offer.is_some() { tr("Pasang Program").into() } else { tr("Program Terpasang").into() } }
    fn draw(&mut self, c: &mut Canvas) {
        let t = theme();
        c.fill(c.bounds(), t.panel);
        if let Some((_, p, scripts)) = &self.offer {
            c.blit(&icons::icon(AppKind::Packages, 72), 24, 22);
            c.text_in(rect(112, 24, c.w - 130, 28), Face::Bold, 19.0, t.text, p.name());
            let old = self.list.iter().find(|o| o.name() == p.name());
            let v = match old { Some(o) if o.version() != p.version() => format!("{} → {}", o.version(), p.version()), _ => p.version().to_string() };
            c.text_in(rect(112, 52, c.w - 130, 20), Face::Ui, 13.0, t.dim, &trf("Versi {}", v));
            c.text_in(rect(112, 72, c.w - 130, 20), Face::Ui, 13.0, t.dim, &human(p.size()));
            let (a, b) = two_lines(Face::Ui, 14.0, p.summary(), c.w - 48);
            siger::rule(c, 24, 111, c.w - 48);
            c.text_in(rect(24, 128, c.w - 48, 20), Face::Ui, 14.0, t.text, &a);
            c.text_in(rect(24, 148, c.w - 48, 20), Face::Ui, 14.0, t.text, &b);
            c.text_in(rect(24, 176, c.w - 48, 20), Face::Ui, 12.0, t.dim, &trf("Pembuat: {}", p.get("Maintainer")));
            let mut y = 202;
            let mut note = |c: &mut Canvas, col, s: &str| { let (a, b) = two_lines(Face::Ui, 13.0, s, c.w - 48); for l in [a, b] { if !l.is_empty() { c.text_in(rect(24, y, c.w - 48, 20), Face::Ui, 13.0, col, &l); y += 20 } } y += 6 };
            if let Some(e) = &self.error { note(c, 0xffd9484d, e) } else {
                note(c, t.dim, tr("Program dari paket bisa membaca dan mengubah berkas Anda. Pasang hanya dari sumber yang Anda percaya."));
                if *scripts { note(c, t.dim, tr("Skrip pemasangan di dalam paket ini tidak dijalankan.")) }
            }
            let (no, yes) = self.buttons();
            if self.job.is_some() { siger::gold(c, 54, no.y + 30, 60, self.shine); c.text_in(rect(96, no.y, c.w - 120, 32), Face::Ui, 13.0, t.dim, tr("Sedang memasang…")) }
            else {
                button(c, no, tr(if self.error.is_some() { "Tutup" } else { "Batal" }), false);
                if self.unknown { button(c, yes, tr("Kirim"), true) }
                if self.error.is_none() { button(c, yes, tr(if old.is_some() { "Perbarui" } else { "Pasang" }), true) }
            }
            return;
        }
        if let Some(e) = &self.error { let (a, b) = two_lines(Face::Ui, 14.0, e, c.w - 40); c.text_center(rect(0, c.h / 2 - 22, c.w, 22), Face::Ui, 14.0, t.text, &a); c.text_center(rect(0, c.h / 2, c.w, 22), Face::Ui, 14.0, t.text, &b); return }
        if self.list.is_empty() {
            c.text_center(rect(0, c.h / 2 - 22, c.w, 22), Face::Ui, 14.0, t.text, tr("Belum ada program tambahan."));
            c.text_center(rect(0, c.h / 2 + 2, c.w, 22), Face::Ui, 13.0, t.dim, tr("Program baru ada di App Store."));
        }
        for (i, p) in self.list.iter().enumerate() {
            let r = self.row(i);
            c.rrect(r, 9, t.bg);
            c.rrect_outline(r, 9, 1.0, t.line);
            let w = r.w - 140;
            c.text_in(rect(r.x + 14, r.y + 6, w, 20), Face::Bold, 14.0, t.text, &format!("{} {}", p.name(), p.version()));
            c.text_in(rect(r.x + 14, r.y + 27, w, 18), Face::Ui, 12.0, t.dim, &format!("{}  ·  {}", human(p.size()), p.summary()));
            button(c, self.row_button(i), tr(if self.asked == Some(i) { "Yakin?" } else { "Hapus" }), self.asked == Some(i));
        }
    }
    fn event(&mut self, e: Event, cx: &mut Cx) -> bool {
        match e {
            Event::Down { x, y, .. } if self.offer.is_some() => {
                let (no, yes) = self.buttons();
                if self.job.is_some() { return false }
                if no.contains(x, y) { cx.close() } else if yes.contains(x, y) { if self.unknown { self.send(cx) } else { self.install() } }
                true
            }
            Event::Down { x, y, .. } if self.error.is_none() => { match (0..self.list.len()).find(|i| self.row_button(*i).contains(x, y)) { Some(i) => self.remove(i), None => self.asked = None } true }
            Event::Wheel { dy, .. } => { self.scroll = (self.scroll - dy * 48).clamp(0, (self.list.len() as i32 * ROW + 18 - self.h).max(0)); true }
            Event::Key { key: Key::Enter, .. } if self.offer.is_some() => { if self.unknown { self.send(cx) } else { self.install() } true }
            Event::Key { key: Key::Esc, .. } if self.job.is_none() => { cx.close(); true }
            _ => false,
        }
    }
    fn resized(&mut self, w: i32, h: i32) { (self.w, self.h) = (w, h) }
    fn busy(&self) -> bool { self.job.is_some() }
    fn idle(&mut self, cx: &mut Cx) -> bool {
        let n = siger::turning(self.since.elapsed().as_millis());
        self.finish(cx) || std::mem::replace(&mut self.shine, n) != n
    }
    /// Half a package is worse than waiting a second.
    fn may_close(&mut self) -> bool { self.job.is_none() }
}
