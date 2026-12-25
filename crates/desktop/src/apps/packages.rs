//! Installs a package that was opened, and lists the installed ones so that they can be removed.
//! It has no rights of its own: `dpkg` does the work, through sudo, with the password typed here.
use super::users::run;
use crate::{app::*, field::Field, gate, gfx::*, icons, programs};
use accounts::Error;
use deb::{Control, Problem, System};
use std::ffi::OsString;
use std::path::PathBuf;
use std::process::Command;
use std::thread::JoinHandle;

struct Job { install: bool, name: String, done: JoinHandle<Result<(), Error>> }

pub struct Packages {
    /// The package that was opened, and what it says about itself.
    offer: Option<(PathBuf, Control, bool)>,
    /// Why it cannot be installed at all.
    error: Option<String>,
    /// Why it did not work just now.
    refused: Option<String>,
    password: Field, me: String, list: Vec<Control>, asked: Option<usize>, job: Option<Job>, scroll: i32, w: i32, h: i32,
}

const ROW: i32 = 58;
/// The part at the bottom that asks for the password before a program is removed.
const ASK: i32 = 88;

fn system() -> System { System::new(programs::root(), env!("CARGO_PKG_VERSION")) }

fn explain(p: &Problem) -> String {
    match p {
        Problem::Io(e) => trf("Paket ini tidak bisa dipakai: {}", e),
        Problem::Architecture(a) => trf("Paket ini dibuat untuk prosesor {}.", a),
        Problem::Needs(d) => trf("Paket ini membutuhkan {}, yang tidak ada di AzzrOS.", d),
        Problem::Taken { path, .. } => trf("Paket ini ingin mengganti berkas milik yang lain: /{}", path),
        Problem::NeededBy(p) => trf("Masih dibutuhkan oleh {}.", p),
        Problem::NotInstalled(p) => trf("{} tidak terpasang.", p),
    }
}

impl Packages {
    pub fn new(path: Option<PathBuf>) -> Self {
        let mut p = Packages { offer: None, error: None, refused: None, password: Field::secret(), me: std::env::var("USER").unwrap_or_default(), list: system().installed(), asked: None, job: None, scroll: 0, w: 520, h: 400 };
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
    /// Where the password goes: above the buttons, or below the list.
    fn field(&self) -> Rect { if self.offer.is_some() { rect(24, self.h - 94, self.w - 48, 32) } else { rect(24, self.h - 48, self.w - 172, 32) } }
    fn start(&mut self, install: bool, name: String, what: OsString) {
        let (sudo, input) = (programs::root().join("bin/sudo"), format!("{}\n", self.password.text));
        self.refused = None;
        let done = std::thread::spawn(move || {
            // "dpkg: x.deb: what is wrong"
            let about = format!("dpkg: {}: ", what.to_string_lossy());
            run(Command::new(sudo).args(["-S", "dpkg", if install { "-i" } else { "-r" }]).arg(&what), &input).map_err(|e| match e { Error::Other(s) => Error::Other(s.trim_start_matches(&about).into()), e => e })
        });
        self.job = Some(Job { install, name, done });
    }
    fn install(&mut self) {
        if self.job.is_some() || self.error.is_some() { return }
        if let Some((f, c, _)) = &self.offer { let (n, f) = (c.name().to_string(), f.clone().into_os_string()); self.start(true, n, f) }
    }
    fn remove(&mut self) {
        if self.job.is_some() { return }
        if let Some(c) = self.asked.and_then(|i| self.list.get(i)) { let n = c.name().to_string(); self.start(false, n.clone(), n.into()) }
    }
    fn ask(&mut self, i: Option<usize>) {
        if self.job.is_some() { return }
        self.asked = i;
        self.refused = None;
        self.password.text.clear();
        // The row stays in sight above the part that asks.
        if let Some(i) = i { let hidden = self.row(i).bottom() + 12 - (self.h - ASK); if hidden > 0 { self.scroll += hidden } } else { self.scroll(0) }
    }
    fn scroll(&mut self, by: i32) {
        let room = self.h - if self.asked.is_some() { ASK } else { 0 };
        self.scroll = (self.scroll + by).clamp(0, (self.list.len() as i32 * ROW + 18 - room).max(0));
    }
    fn finish(&mut self, cx: &mut Cx) -> bool {
        if !self.job.as_ref().is_some_and(|j| j.done.is_finished()) { return false }
        let Some(job) = self.job.take() else { return false };
        match job.done.join().unwrap_or_else(|_| Err(Error::Other("?".into()))) {
            Ok(()) => {
                cx.toast(trf(if job.install { "{} sudah terpasang." } else { "{} sudah dihapus." }, &job.name));
                (self.offer, self.asked, self.scroll) = (None, None, 0);
                self.password.text.clear();
            }
            Err(e) => {
                if e == Error::WrongPassword { self.password.text.clear() }
                self.refused = Some(match e { Error::Other(s) => explain(&Problem::parse(&s)), e => gate::explain(&e) });
            }
        }
        self.list = system().installed();
        self.asked = self.asked.filter(|i| self.list.get(*i).is_some_and(|c| c.name() == job.name));
        true
    }
    fn draw_password(&self, c: &mut Canvas) {
        let (t, r) = (theme(), self.field());
        c.text_in(rect(r.x, r.y - 22, r.w, 20), Face::Ui, 13.0, t.dim, &trf("Kata sandi {}", &self.me));
        self.password.draw(c, r, self.job.is_none());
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
            c.text_in(rect(24, 112, c.w - 48, 20), Face::Ui, 14.0, t.text, &a);
            c.text_in(rect(24, 132, c.w - 48, 20), Face::Ui, 14.0, t.text, &b);
            c.text_in(rect(24, 164, c.w - 48, 20), Face::Ui, 12.0, t.dim, &trf("Pembuat: {}", p.get("Maintainer")));
            let mut y = 192;
            let mut note = |c: &mut Canvas, col, s: &str| { let (a, b) = two_lines(Face::Ui, 13.0, s, c.w - 48); for l in [a, b] { if !l.is_empty() { c.text_in(rect(24, y, c.w - 48, 20), Face::Ui, 13.0, col, &l); y += 20 } } y += 6 };
            if let Some(e) = self.error.as_ref().or(self.refused.as_ref()) { note(c, 0xffd9484d, e) } else {
                note(c, t.dim, tr("Program dari paket bisa membaca dan mengubah berkas Anda. Pasang hanya dari sumber yang Anda percaya."));
                if *scripts { note(c, t.dim, tr("Skrip pemasangan di dalam paket ini tidak dijalankan.")) }
            }
            if self.error.is_none() { self.draw_password(c) }
            let (no, yes) = self.buttons();
            if self.job.is_some() { c.text_in(rect(24, no.y, 200, 32), Face::Ui, 13.0, t.dim, tr("Sedang memasang…")) }
            else {
                button(c, no, tr(if self.error.is_some() { "Tutup" } else { "Batal" }), false);
                if self.error.is_none() { button(c, yes, tr(if old.is_some() { "Perbarui" } else { "Pasang" }), true) }
            }
            return;
        }
        if let Some(e) = &self.error { let (a, b) = two_lines(Face::Ui, 14.0, e, c.w - 40); c.text_center(rect(0, c.h / 2 - 22, c.w, 22), Face::Ui, 14.0, t.text, &a); c.text_center(rect(0, c.h / 2, c.w, 22), Face::Ui, 14.0, t.text, &b); return }
        if self.list.is_empty() {
            c.text_center(rect(0, c.h / 2 - 22, c.w, 22), Face::Ui, 14.0, t.text, tr("Belum ada program tambahan."));
            c.text_center(rect(0, c.h / 2 + 2, c.w, 22), Face::Ui, 13.0, t.dim, tr("Buka berkas .deb dari Berkas untuk memasangnya."));
        }
        for (i, p) in self.list.iter().enumerate() {
            let r = self.row(i);
            if r.y >= c.h { break }
            c.rrect(r, 9, t.bg);
            if self.asked == Some(i) { c.rrect_outline(r, 9, 2.0, t.accent) } else { c.rrect_outline(r, 9, 1.0, t.line) }
            let w = r.w - 140;
            c.text_in(rect(r.x + 14, r.y + 6, w, 20), Face::Bold, 14.0, t.text, &format!("{} {}", p.name(), p.version()));
            c.text_in(rect(r.x + 14, r.y + 27, w, 18), Face::Ui, 12.0, t.dim, &format!("{}  ·  {}", human(p.size()), p.summary()));
            button(c, self.row_button(i), tr("Hapus"), false);
        }
        if self.asked.is_some() {
            c.fill(rect(0, c.h - ASK, c.w, ASK), t.panel);
            c.fill(rect(0, c.h - ASK, c.w, 1), t.line);
            self.draw_password(c);
            // Over the label, which is less important then.
            if let Some(e) = &self.refused { let r = self.field(); let r = rect(24, r.y - 24, c.w - 48, 22); c.fill(r, t.panel); c.text_in(r, Face::Ui, 13.0, 0xffd9484d, e) }
            let (_, yes) = self.buttons();
            button(c, yes, if self.job.is_some() { "…" } else { tr("Hapus") }, self.job.is_none());
        }
    }
    fn event(&mut self, e: Event, cx: &mut Cx) -> bool {
        match e {
            Event::Down { x, y, .. } if self.offer.is_some() => {
                let (no, yes) = self.buttons();
                if self.job.is_some() { return false }
                if no.contains(x, y) { cx.close() } else if yes.contains(x, y) { self.install() }
                true
            }
            Event::Down { x, y, .. } if self.asked.is_some() && y >= self.h - ASK => { if self.buttons().1.contains(x, y) { self.remove() } true }
            Event::Down { x, y, .. } if self.error.is_none() => { let i = (0..self.list.len()).find(|i| self.row_button(*i).contains(x, y)); self.ask(i); true }
            Event::Wheel { dy, .. } => { self.scroll(-dy * 48); true }
            Event::Key { key: Key::Enter, .. } if self.offer.is_some() => { self.install(); true }
            Event::Key { key: Key::Enter, .. } if self.asked.is_some() => { self.remove(); true }
            Event::Key { key: Key::Esc, .. } if self.asked.is_some() => { self.ask(None); true }
            Event::Key { key: Key::Esc, .. } if self.job.is_none() => { cx.close(); true }
            Event::Key { key, mods } if self.job.is_none() && self.error.is_none() && (self.offer.is_some() || self.asked.is_some()) => self.password.key(key, mods),
            _ => false,
        }
    }
    fn resized(&mut self, w: i32, h: i32) { (self.w, self.h) = (w, h); self.scroll(0) }
    fn busy(&self) -> bool { self.job.is_some() }
    fn idle(&mut self, cx: &mut Cx) -> bool { self.finish(cx) }
    /// Half a package is worse than waiting a second.
    fn may_close(&mut self) -> bool { self.job.is_none() }
}
