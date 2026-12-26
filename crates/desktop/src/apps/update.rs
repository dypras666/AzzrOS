// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! The "Pembaruan" page of Settings: versions of the system and the kernel.
//!
//! The `update` command does all the work. Installing happens in a process of its own that reports to a file, so it
//! goes on when this window is closed, and the page picks it up again when it is opened.
use crate::{app::*, gfx::*, icons};
use std::cell::RefCell;
use std::io::{BufRead, BufReader, Read};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};

const RED: Color = 0xffd9484d;
const GREEN: Color = 0xff3f9f4a;

/// Something newer on a server, or what there is if nothing is.
#[derive(Default, Clone)]
struct Offer { name: String, size: u64, newer: bool, kind: String, error: String }

/// The running installation, as its report tells it.
struct Live { log: Vec<String>, stage: String, pct: u64, n: u64, size: u64, rate: f64, seen: (Instant, u64), pid: i32, end: Option<Result<(), String>>, since: Instant }
impl Live {
    fn new() -> Self { let now = Instant::now(); Live { log: vec![], stage: String::new(), pct: 0, n: 0, size: 0, rate: 0.0, seen: (now, 0), pid: 0, end: None, since: now } }
    fn read(&mut self, text: &str) {
        self.log.clear();
        for l in text.lines() {
            let (k, v) = l.split_once(' ').unwrap_or((l, ""));
            match k {
                "pid" => self.pid = v.parse().unwrap_or(0),
                "log" => self.log.push(v.into()),
                "stage" => {
                    let w: Vec<&str> = v.split(' ').collect();
                    let num = |i: usize| w.get(i).and_then(|x| x.parse().ok()).unwrap_or(0);
                    (self.stage, self.pct, self.n, self.size) = (w[0].into(), num(1), num(2), num(3));
                }
                "done" => self.end = Some(Ok(())),
                "error" => { self.log.push(v.into()); self.end = Some(Err(v.into())) }
                // Whatever else a dying program says is worth seeing.
                _ => if !l.is_empty() { self.log.push(l.into()) },
            }
        }
        let secs = self.seen.0.elapsed().as_secs_f64();
        if self.stage != "download" { self.seen = (Instant::now(), self.n); self.rate = 0.0 }
        else if secs >= 0.9 {
            let now = self.n.saturating_sub(self.seen.1) as f64 / secs;
            // The first figure counts what was there already.
            self.rate = if self.seen.1 == 0 { 0.0 } else if self.rate == 0.0 { now } else { self.rate * 0.7 + now * 0.3 };
            self.seen = (Instant::now(), self.n);
        }
    }
}

#[derive(Default)]
pub struct Updates {
    name: String, version: String, running: String, pending: String, bad: String, back: bool,
    /// Somebody who is not an administrator can only look.
    guest: bool,
    /// Bytes there, bytes in all, and what it is: work that was cut short.
    job: Option<(u64, u64, String)>,
    system: Option<Offer>, kernel: Option<Offer>, notes: Vec<String>, checked: Option<i64>,
    edge: bool, skip: [bool; 2], sure: bool, detail: bool, error: String,
    call: Option<Receiver<Option<String>>>, checking: bool, live: Option<Live>,
    /// The page has just been opened, and looks for something newer once it knows how things stand.
    fresh: bool,
}

fn report() -> PathBuf { std::env::var_os("AMR_UPDATE_RUN").map_or_else(|| "/run/update".into(), PathBuf::from) }

/// What init says about an update at the last start, once. For `notice`.
pub fn news() -> Option<String> {
    let f = report().join("notice");
    let t = std::fs::read_to_string(&f).ok()?;
    let _ = std::fs::remove_file(f);
    Some(t)
}
/// The same for people, in the language of whoever has logged in.
pub fn notice(news: &str) -> Option<String> {
    let (k, v) = news.trim().split_once(' ')?;
    Some(match k {
        "failed" => trf("{} gagal dijalankan. Versi sebelumnya dipakai lagi.", pretty(v)),
        "trial" => trf("Sekarang memakai {}.", pretty(v)),
        "job" => tr("Pembaruan belum selesai. Lanjutkan di Pengaturan.").into(),
        _ => return None,
    })
}

/// "system 0.2.1, kernel 7.3.10-edge-arm64" as people know them.
fn pretty(s: &str) -> String {
    s.split(", ").map(|w| match w.split_once(' ') { Some(("system", v)) => format!("SigerOS {v}"), Some(("kernel", v)) => format!("Linux {}", short(v)), _ => tr("versi bawaan").into() }).collect::<Vec<_>>().join(" + ")
}
/// "6.18.70-current-arm64" without what is the same for all of them.
fn short(release: &str) -> &str { release.trim_end_matches("-arm64").trim_end_matches("-current") }

/// Errors come in English from the command; the ones people can do something about are translated.
fn explain(e: &str) -> String {
    for (what, t) in [("only administrators", "Hanya admin yang boleh melakukan itu."), ("no update server", "Server pembaruan SigerOS belum diatur."), ("without a key", "Server pembaruan SigerOS belum diatur."), ("not enough space", "Ruang disk tidak cukup."), ("no data partition", "Tidak ada disk untuk menyimpan pembaruan."),
        ("signed index", "Isi unduhan tidak asli. Coba lagi nanti."), ("expected key", "Isi unduhan tidak asli. Coba lagi nanti."), ("only valid until", "Daftar pembaruan sudah kedaluwarsa. Coba lagi nanti."), ("server said 404", "Belum ada pembaruan di server."), ("still being tried", "Versi baru masih diuji. Coba lagi sebentar."), ("self-test", "Versi ini tidak bisa berjalan di komputer ini."),
        ("onnection", "Koneksi terputus."), ("timed out", "Koneksi terputus."), ("lookup", "Tidak ada koneksi internet."), ("resolve", "Tidak ada koneksi internet."), ("unreachable", "Tidak ada koneksi internet."), ("Try again", "Tidak ada koneksi internet.")] {
        if e.contains(what) { return trd(t).into() }
    }
    trf("Gagal: {}", e)
}
/// For texts from a table; `tr` with a literal is what the translation test looks for.
fn trd(s: &'static str) -> &'static str { tr(s) }

fn width(c: &Canvas) -> i32 { c.w - X - 28 }
const X: i32 = super::settings::SIDE + 28;
fn row(i: i32, w: i32) -> Rect { rect(X, 134 + i * 54, w, 48) }
fn branch(i: i32, w: i32) -> Rect { rect(X + w - 172 + i * 84, 134 + 54 + 11, 80, 26) }
fn main_button() -> Rect { rect(X, 352, 132, 34) }
fn second_button() -> Rect { rect(X + 142, 352, 158, 34) }
fn detail_button(w: i32) -> Rect { rect(X + w - 92, 352, 92, 34) }

impl Updates {
    fn ask(&mut self, args: &[&str]) {
        // Looking can take long without a connection, so it gives way to everything else.
        if self.call.is_some() && !self.checking { return }
        self.error.clear();
        self.checking = args[0] == "check";
        let mut c = Command::new(std::env::var_os("AMR_UPDATE").unwrap_or_else(|| "/bin/update".into()));
        c.args(args).arg("-m").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            match c.spawn() {
                Ok(mut p) => {
                    for l in p.stdout.take().into_iter().flat_map(|o| BufReader::new(o).lines()).map_while(Result::ok) { let _ = tx.send(Some(l)); }
                    let mut e = String::new();
                    if let Some(x) = p.stderr.take() { let _ = x.take(4096).read_to_string(&mut e); }
                    if !p.wait().is_ok_and(|s| s.success()) { let _ = tx.send(Some(format!("error {}", e.trim().trim_start_matches("update: ")))); }
                }
                Err(e) => { let _ = tx.send(Some(format!("error {e}"))); }
            }
            let _ = tx.send(None);
        });
        self.call = Some(rx);
    }
    pub fn opened(&mut self) { self.sure = false; if self.live.is_none() && !self.checking { self.fresh = true; self.ask(&["status"]) } }
    fn look(&mut self) { self.ask(if self.edge { &["check", "--edge"] } else { &["check"] }) }

    fn hear(&mut self, l: &str) {
        let (k, v) = l.split_once(' ').unwrap_or((l, ""));
        let offer = |v: &str| { let w: Vec<&str> = v.split(' ').collect(); Offer { name: w[0].into(), size: w.get(1).and_then(|n| n.parse().ok()).unwrap_or(0), newer: w.get(2) == Some(&"1"), kind: w.get(3).unwrap_or(&"").to_string(), error: String::new() } };
        match k {
            // The first line of every status: what is not mentioned after it is no longer so.
            "name" => { self.name = v.into(); self.pending.clear(); self.bad.clear(); self.job = None }
            "version" => self.version = v.into(), "running" => self.running = v.into(), "pending" => self.pending = v.into(), "bad" => self.bad = v.into(),
            "back" => self.back = v == "1", "admin" => self.guest = v == "0",
            "busy" => if v == "1" && self.live.is_none() { self.live = Some(Live::new()) },
            "job" => { let mut w = v.splitn(3, ' '); let mut num = || w.next().and_then(|n| n.parse().ok()).unwrap_or(0); self.job = Some((num(), num(), w.next().unwrap_or("").into())) }
            "system" => { self.system = Some(offer(v)); self.notes.clear(); self.skip[0] = self.bad.contains(&format!("system {}", self.system.as_ref().map_or("", |o| &o.name))) }
            "kernel" => { self.kernel = Some(offer(v)); self.skip[1] = self.bad.contains(&format!("kernel {}", self.kernel.as_ref().map_or("", |o| &o.name))) }
            "system-error" => { self.system = Some(Offer { error: v.into(), ..Offer::default() }); self.notes.clear() }
            "kernel-error" => self.kernel = Some(Offer { error: v.into(), ..Offer::default() }),
            "note" => self.notes.push(v.into()),
            "checked" => self.checked = v.parse().ok(),
            "error" => self.error = v.into(),
            _ => {}
        }
    }
    /// Returns true when there is something new to show.
    pub fn tick(&mut self) -> bool {
        let mut changed = false;
        if let Some(rx) = &self.call {
            let got: Vec<_> = rx.try_iter().collect();
            changed |= !got.is_empty();
            for l in got { match l { Some(l) => self.hear(&l), None => { self.call = None; self.checking = false } } }
            if self.call.is_none() && std::mem::take(&mut self.fresh) {
                let old = self.checked.is_none_or(|at| now_secs() - at > 3600);
                if old && self.live.is_none() && self.job.is_none() && self.pending.is_empty() && self.error.is_empty() { self.look() }
            }
        }
        // Until the command has answered, the report may still be the one from last time.
        let asking = self.call.is_some();
        if let Some(live) = self.live.as_mut().filter(|_| !asking) {
            changed = true;
            if let Ok(t) = std::fs::read_to_string(report().join("log")) { live.read(&t) }
            // A process that vanished without a last word was stopped or crashed; what it had is kept.
            // It belongs to root, so not being allowed to signal it means that it is there.
            let there = if live.pid > 0 { unsafe { libc::kill(live.pid, 0) == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM) } } else { self.error.is_empty() && live.since.elapsed() < Duration::from_secs(5) };
            if live.end.is_some() || !there {
                if let Some(Err(e)) = &live.end { self.error = e.clone() }
                if live.end == Some(Ok(())) { self.system = None; self.kernel = None; self.notes.clear(); self.checked = None }
                let error = self.error.clone();
                self.live = None;
                self.call = None;
                self.ask(&["status"]);
                self.error = error;
            }
        }
        changed
    }

    /// What would be installed: system, kernel.
    fn chosen(&self) -> [bool; 2] { [&self.system, &self.kernel].map(|o| o.as_ref().is_some_and(|o| o.newer)).into_iter().zip(self.skip).map(|(n, s)| n && !s).collect::<Vec<_>>().try_into().unwrap_or_default() }
    /// The main button: what makes sense next.
    fn next(&self) -> &'static str {
        if self.live.is_some() { "Jeda" } else if self.guest { if self.pending.is_empty() { "Periksa" } else { "Mulai Ulang" } } else if self.job.is_some() { "Lanjutkan" } else if self.chosen().contains(&true) { "Pasang" } else if !self.pending.is_empty() { "Mulai Ulang" } else { "Periksa" }
    }
    fn second(&self) -> Option<&'static str> {
        if self.live.is_some() || self.guest { None } else if self.job.is_some() { Some("Batalkan") } else if self.back { Some(if self.sure { "Yakin?" } else { "Versi Sebelumnya" }) } else { None }
    }
    fn may_pause(&self) -> bool { !self.guest && self.live.as_ref().is_some_and(|l| l.pid > 0 && matches!(l.stage.as_str(), "download" | "wait")) }

    fn status(&self) -> (String, Color) {
        let t = theme();
        if let Some(l) = &self.live {
            return (match l.stage.as_str() {
                "download" => {
                    let mut s = format!("{} · {} / {}", trf("Mengunduh {}%", l.pct), human(l.n), human(l.size));
                    if l.rate > 1024.0 { s += &format!(" · {}/s · {}", human(l.rate as u64), left((l.size - l.n) as f64 / l.rate)) }
                    s
                }
                "wait" => tr("Koneksi terputus. Mencoba lagi sendiri…").into(),
                "unpack" => trf("Membongkar {}%", l.pct), "pack" => trf("Memasang {}%", l.pct),
                _ => tr("Memeriksa…").into(),
            }, t.text);
        }
        if self.checking { return (tr("Memeriksa…").into(), t.text) }
        if let Some((n, size, what)) = &self.job {
            let s = format!("{} ({} / {})", trf("{} belum selesai", pretty(what)), human(*n), human(*size));
            return if self.error.is_empty() { (s, t.text) } else { (format!("{} {s}", explain(&self.error)), RED) };
        }
        if !self.error.is_empty() { return (explain(&self.error), RED) }
        if !self.pending.is_empty() { return (trf("{} dipakai setelah mulai ulang.", pretty(&self.pending)), GREEN) }
        if let Some(at) = self.checked {
            if [&self.system, &self.kernel].into_iter().flatten().any(|o| o.newer) { return (tr("Pembaruan tersedia.").into(), t.text) }
            let (.., h, m, _) = civil(at + CURRENT_OFFSET.with(|o| *o.borrow()) as i64 * 3600);
            return if [&self.system, &self.kernel].into_iter().flatten().all(|o| o.error.is_empty()) { (trf("Semua sudah terbaru. Diperiksa pukul {}.", crate::lang::time(h, m)), GREEN) } else { (String::new(), t.text) };
        }
        if !self.bad.is_empty() { return (trf("{} gagal dijalankan. Versi sebelumnya dipakai lagi.", pretty(&self.bad)), RED) }
        (String::new(), t.text)
    }

    pub fn draw(&self, c: &mut Canvas, utc_offset: i32) {
        CURRENT_OFFSET.with(|o| *o.borrow_mut() = utc_offset);
        let (t, w) = (theme(), width(c));
        c.rrect(rect(X, 56, w, 66), 10, t.panel);
        c.blit(&icons::icon(AppKind::About, 44), X + 11, 67);
        c.text_in(rect(X + 68, 66, w - 80, 24), Face::Bold, 16.0, t.text, &format!("{} {}", self.name, self.version));
        c.text_in(rect(X + 68, 90, w - 80, 20), Face::Ui, 12.0, t.dim, &format!("Linux {}", self.running));

        if self.detail { self.draw_log(c, w) } else { self.draw_offers(c, w) }

        let (s, colour) = self.status();
        let (a, b) = two_lines(Face::Ui, 13.0, &s, w);
        c.text_in(rect(X, 296, w, 18), Face::Ui, 13.0, colour, &a);
        c.text_in(rect(X, 314, w, 18), Face::Ui, 13.0, colour, &b);
        let done = match (&self.live, &self.job) {
            (Some(l), _) => {
                // The stages share one bar; downloading takes the longest.
                let (from, len) = match l.stage.as_str() { "download" | "wait" => (0, 70), "unpack" => (70, 20), "pack" => (90, 10), _ => (0, 0) };
                let part = if l.stage == "wait" { l.n * 100 / l.size.max(1) } else { l.pct };
                Some(from + len * part as i32 / 100)
            }
            (None, Some((n, size, _))) => Some((n * 70 / size.max(&1)) as i32),
            _ => None,
        };
        if let Some(p) = done {
            let r = rect(X, 337, w, 6);
            c.rrect(r, 3, t.line);
            c.rrect(rect(r.x, r.y, (w * p.min(100) / 100).max(6), 6), 3, if self.live.is_some() { t.accent } else { t.dim });
        }
        if self.live.is_none() || self.may_pause() { if self.call.is_none() || self.live.is_some() { button(c, main_button(), trd(self.next()), self.live.is_none()) } }
        if self.call.is_none() || self.checking { if let Some(s) = self.second() { button(c, second_button(), trd(s), false) } }
        button(c, detail_button(w), tr("Rincian"), false);
        let (a, b) = two_lines(Face::Ui, 12.0, if self.guest { tr("Hanya admin yang bisa memasang pembaruan.") } else { tr("Bila versi baru gagal, versi sebelumnya dipakai lagi otomatis.") }, w);
        c.text(X, 396, Face::Ui, 12.0, t.dim, &a);
        c.text(X, 412, Face::Ui, 12.0, t.dim, &b);
    }

    fn draw_offers(&self, c: &mut Canvas, w: i32) {
        let t = theme();
        for (i, (what, o)) in [(if self.name.is_empty() { "SigerOS" } else { &self.name }, &self.system), (tr("Kernel Linux"), &self.kernel)].into_iter().enumerate() {
            let r = row(i as i32, w);
            c.rrect_outline(r, 8, 1.0, t.line);
            let newer = o.as_ref().is_some_and(|o| o.newer);
            let on = newer && !self.skip[i];
            let b = rect(r.x + 13, r.y + 15, 18, 18);
            if on { c.rrect(b, 5, t.accent); c.text_center(b, Face::Bold, 12.0, 0xffffffff, "✓") } else if newer { c.rrect_outline(b, 5, 1.5, t.dim) } else { c.circle(b.x as f32 + 9.0, b.y as f32 + 9.0, 4.0, if o.as_ref().is_some_and(|o| o.error.is_empty()) { GREEN } else { t.line }) }
            let room = if i == 1 { w - 44 - 184 } else { w - 56 };
            let (title, sub) = match o {
                Some(o) if o.newer => (format!("{what} {}", short(&o.name)), match o.kind.as_str() { "security" => format!("{} · {}", tr("Perbaikan keamanan"), human(o.size)), "patch" => format!("{} · {}", tr("Perbaikan"), human(o.size)), "feature" => format!("{} · {}", tr("Versi baru"), human(o.size)), _ => human(o.size) }),
                Some(o) if o.error.is_empty() => (what.to_string(), tr("Sudah terbaru").into()),
                Some(o) => (what.to_string(), explain(&o.error)),
                None => (what.to_string(), tr("Belum diperiksa").into()),
            };
            c.text_in(rect(r.x + 42, r.y + 6, room, 18), Face::Bold, 13.0, t.text, &title);
            c.text_in(rect(r.x + 42, r.y + 25, room, 16), Face::Ui, 12.0, t.dim, &sub);
        }
        button(c, branch(0, w), tr("Stabil"), !self.edge);
        button(c, branch(1, w), tr("Terbaru"), self.edge);
        for (i, n) in self.notes.iter().take(2).enumerate() { c.text_in(rect(X, 248 + i as i32 * 18, w, 18), Face::Ui, 12.0, t.dim, &format!("• {n}")) }
    }

    /// What the command itself reports, as it would in a terminal.
    fn draw_log(&self, c: &mut Canvas, w: i32) {
        let r = rect(X, 134, w, 150);
        c.rrect(r, 8, 0xff1e1f22);
        let last = LAST.with(|l| l.borrow().clone());
        let lines = self.live.as_ref().map_or(&last, |l| &l.log);
        LAST.with(|l| { if self.live.is_some() { l.borrow_mut().clone_from(lines) } });
        if lines.is_empty() { c.text(r.x + 12, r.y + 10, Face::Mono, 11.0, 0xffa0a2a8, "$ update"); }
        for (i, l) in lines[lines.len().saturating_sub(9)..].iter().enumerate() { c.text_in(rect(r.x + 12, r.y + 8 + i as i32 * 15, r.w - 24, 15), Face::Mono, 11.0, 0xffd6d8dd, l) }
    }

    pub fn click(&mut self, x: i32, y: i32, w: i32, cx: &mut Cx) {
        let w = w - X - 28;
        let sure = std::mem::take(&mut self.sure);
        if detail_button(w).contains(x, y) { self.detail = !self.detail; return }
        if self.live.is_some() { if main_button().contains(x, y) && self.may_pause() { self.ask(&["pause"]) } return }
        if self.call.is_some() && !(self.checking && second_button().contains(x, y)) { return }
        if !self.detail {
            for i in 0..2 {
                if branch(i, w).contains(x, y) { if self.edge != (i == 1) { self.edge = i == 1; self.kernel = None; self.checked = None } return }
            }
            for i in 0..2 { if row(i, w).contains(x, y) { self.skip[i as usize] ^= true; return } }
        }
        if main_button().contains(x, y) {
            match self.next() {
                "Mulai Ulang" => cx.actions.push(Action::Restart),
                "Lanjutkan" => self.run(&["start", "resume"]),
                "Pasang" => {
                    let [system, kernel] = self.chosen();
                    let mut a = vec!["start"];
                    if system { a.push("system") }
                    if kernel { a.push("kernel"); if self.edge { a.push("--edge") } }
                    self.run(&a)
                }
                _ => self.look(),
            }
        } else if second_button().contains(x, y) {
            match self.second() {
                Some("Batalkan") => { self.ask(&["cancel"]); self.job = None }
                Some("Yakin?") if sure => { self.ask(&["rollback"]); self.checked = None }
                Some(_) => self.sure = true,
                None => {}
            }
        }
    }
    fn run(&mut self, a: &[&str]) {
        LAST.with(|l| l.borrow_mut().clear());
        self.ask(a);
        self.live = Some(Live::new());
    }
}

/// Looks for a newer SigerOS now and then, so that nobody has to think of it. It only tells the administrators;
/// installing stays their decision.
pub struct Watch { next: Instant, page: Updates, told: String }
impl Watch {
    pub fn after(d: Duration) -> Watch { Watch { next: Instant::now() + d, page: Updates::default(), told: String::new() } }
    /// Returns what to say, once for each version.
    pub fn tick(&mut self) -> Option<String> {
        let Some(rx) = &self.page.call else {
            // The kernel is left out: it has a new version every few weeks, and its index is large.
            if Instant::now() >= self.next { self.page = Updates::default(); self.page.ask(&["check", "system"]) }
            return None;
        };
        let got: Vec<_> = rx.try_iter().collect();
        let done = got.contains(&None);
        for l in got.into_iter().flatten() { self.page.hear(&l) }
        if !done { return None }
        self.page.call = None;
        let p = &self.page;
        // Without an answer the network may not have been up yet.
        self.next = Instant::now() + if p.system.as_ref().is_some_and(|o| o.error.is_empty()) { Duration::from_secs(6 * 3600) } else { Duration::from_secs(600) };
        let new = p.system.as_ref().filter(|o| o.newer && !p.skip[0] && !p.guest && p.live.is_none() && p.job.is_none() && o.name != self.told)?;
        self.told = new.name.clone();
        Some(trf("{} tersedia. Pasang di Pengaturan.", format!("SigerOS {}", new.name)))
    }
}

fn left(secs: f64) -> String { let s = secs.min(359_999.0) as u64; if s >= 60 { format!("{}:{:02}", s / 60, s % 60) } else { format!("0:{s:02}") } }

thread_local! {
    static CURRENT_OFFSET: RefCell<i32> = const { RefCell::new(0) };
    /// The report of the last run, for looking at afterwards.
    static LAST: RefCell<Vec<String>> = const { RefCell::new(vec![]) };
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn a_report() {
        let mut l = Live::new();
        l.read("pid 7\nstage check 0 0 100\nlog Get:1 http://x system 0.2.1 [3 MB]\nstage download 43 430 1000\n");
        assert_eq!((l.pid, l.stage.as_str(), l.pct, l.n, l.size, l.log.len(), l.end.is_none()), (7, "download", 43, 430, 1000, 1, true));
        l.read("pid 7\nlog a\nerror not enough space: 5 MB needed\n");
        assert!(matches!(&l.end, Some(Err(e)) if explain(e) == "Ruang disk tidak cukup."));
        l.read("pid 7\ndone system 0.2.1\n");
        assert_eq!(l.end, Some(Ok(())));
    }
    #[test] fn what_comes_next() {
        let mut u = Updates::default();
        let hear = |u: &mut Updates, t: &str| for l in t.lines() { u.hear(l) };
        hear(&mut u, "name SigerOS\nversion 0.2.0\nrunning 6.18.70-current-arm64\nback 0\n");
        assert_eq!((u.next(), u.second()), ("Periksa", None));
        hear(&mut u, "system 0.2.1 700000 1 patch\nnote A.\nkernel 6.18.70-current-arm64 9 0\nchecked 5\n");
        assert_eq!((u.next(), u.chosen()), ("Pasang", [true, false]));
        hear(&mut u, "name SigerOS\nback 1\npending system 0.2.1\nsystem 0.2.1 700000 0 patch\n");
        assert_eq!((u.next(), u.second()), ("Mulai Ulang", Some("Versi Sebelumnya")));
        hear(&mut u, "name SigerOS\njob 5 10 system 0.2.1, kernel 7.3.10-edge-arm64\n");
        assert_eq!((u.next(), u.second()), ("Lanjutkan", Some("Batalkan")));
        assert!(u.status().0.contains("SigerOS 0.2.1 + Linux 7.3.10-edge"));
        // One that failed here is not chosen by itself.
        hear(&mut u, "name SigerOS\nbad system 0.2.2\nsystem 0.2.2 700000 1 patch\n");
        assert_eq!((u.next(), u.chosen()), ("Periksa", [false, false]));
        assert_eq!(pretty("built-in version"), "versi bawaan");
        // Others see what there is, and that somebody else has to install it.
        hear(&mut u, "name SigerOS\nadmin 0\nback 1\nsystem 0.2.3 700000 1 patch\n");
        assert_eq!((u.next(), u.second()), ("Periksa", None));
        hear(&mut u, "name SigerOS\nadmin 0\npending system 0.2.3\njob 5 10 system 0.2.3\n");
        assert_eq!((u.next(), u.second()), ("Mulai Ulang", None));
        // Labels that reach `tr` through a variable.
        crate::lang::set_lang(1);
        for s in ["Jeda", "Lanjutkan", "Pasang", "Mulai Ulang", "Periksa", "Batalkan", "Yakin?", "Versi Sebelumnya"] { assert_ne!(tr(s), s) }
        for e in ["no update server", "not enough space", "no data partition", "signed index", "server said 404", "only valid until", "still being tried", "self-test", "Connection refused", "lookup"] { assert!(!explain(e).contains(e), "{e}") }
        crate::lang::set_lang(0);
    }
}
