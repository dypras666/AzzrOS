// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

use crate::{app::*, gfx::*, icons, job::*, sharing::FOLDER};
use std::cell::RefCell;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

struct Entry { name: String, dir: bool, size: u64, mtime: i64 }
enum Ask { Rename { from: String, text: String }, NewFolder(String), EmptyTrash, Remove(PathBuf) }
type Loaded = Result<Vec<Entry>, String>;

pub struct Files {
    dir: PathBuf, back: Vec<PathBuf>, list: Vec<Entry>, sel: Option<usize>, scroll: i32, grid: bool, hidden: bool, ask: Option<Ask>,
    error: Option<String>, stamp: Option<std::time::SystemTime>, w: i32, h: i32, places: Vec<(String, PathBuf)>,
    /// Work that is going on, and what to say if it fails.
    job: Option<(&'static str, Job<io::Result<()>>)>, loading: Option<Job<Loaded>>,
}

const SIDE: i32 = 168;
const TOP: i32 = 44;
const ROW: i32 = 28;
const CW: i32 = 112;
const CH: i32 = 104;

/// What was copied or cut, for every window. `cut` means that pasting moves it.
#[derive(Clone)]
struct Picked { path: PathBuf, cut: bool }
thread_local!(static PICKED: RefCell<Option<Picked>> = const { RefCell::new(None) });
thread_local!(static MOUNTS: RefCell<(PathBuf, PathBuf)> = RefCell::new(("/proc/mounts".into(), "/net".into())));
/// For tests: another list of what is mounted, and another place for network folders.
pub fn pretend(mounts: PathBuf, net: PathBuf) { MOUNTS.set((mounts, net)) }

/// On another computer. It may answer late or never, so nothing here may wait for it.
fn is_remote(p: &Path) -> bool { MOUNTS.with_borrow(|m| p.starts_with(&m.1)) }
/// Network folders of this user.
fn mounted() -> Vec<PathBuf> {
    let mine = MOUNTS.with_borrow(|m| m.1.join(std::env::var("USER").unwrap_or_default()));
    let text = MOUNTS.with_borrow(|m| fs::read_to_string(&m.0)).unwrap_or_default();
    text.lines().filter_map(|l| l.split(' ').nth(1)).map(|p| PathBuf::from(p.replace("\\040", " "))).filter(|p| p.starts_with(&mine)).collect()
}
fn places() -> Vec<(String, PathBuf)> {
    let h = home();
    let mut v = vec![(tr("Beranda").into(), h.clone()), (tr("Dokumen").into(), h.join("Dokumen")), (tr("Unduhan").into(), h.join("Unduhan"))];
    if h.join(FOLDER).is_dir() { v.push((tr("Publik").to_string(), h.join(FOLDER))) }
    v.extend([(tr("Tong Sampah").into(), trash()), (tr("Sistem").into(), "/".into())]);
    for p in mounted() {
        let name = |p: &Path| p.file_name().unwrap_or_default().to_string_lossy().into_owned();
        // Two folders with the same name are told apart by the computer they are on.
        let known = v.iter().any(|x| x.0 == name(&p));
        v.push((if known { p.parent().map(name).unwrap_or_default() } else { name(&p) }, p));
    }
    v
}

fn read(dir: &Path, hidden: bool) -> Loaded {
    let mut v: Vec<Entry> = fs::read_dir(dir).map_err(|e| e.to_string())?.flatten().filter_map(|e| {
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') && !hidden { return None }
        let m = fs::metadata(e.path()).or_else(|_| e.metadata()).ok()?;
        let mtime = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs() as i64);
        Some(Entry { name, dir: m.is_dir(), size: m.len(), mtime })
    }).collect();
    v.sort_by_key(|e| (!e.dir, e.name.to_lowercase()));
    Ok(v)
}
fn remove(p: &Path) -> io::Result<()> { if fs::symlink_metadata(p)?.is_dir() { fs::remove_dir_all(p) } else { fs::remove_file(p) } }

fn trash() -> PathBuf { home().join(".Trash") }

/// A name in `dir` that is still free: "a.txt", "a 2.txt", "a 3.txt"...
pub fn free_name(dir: &Path, name: &str) -> PathBuf {
    let (stem, ext) = match name.rsplit_once('.') { Some((s, e)) if !s.is_empty() => (s, format!(".{e}")), _ => (name, String::new()) };
    (1..).map(|n| dir.join(if n == 1 { name.to_string() } else { format!("{stem} {n}{ext}") })).find(|p| p.symlink_metadata().is_err()).unwrap()
}

fn copy_tree(from: &Path, to: &Path) -> io::Result<()> {
    let m = fs::symlink_metadata(from)?;
    if m.is_symlink() { return std::os::unix::fs::symlink(fs::read_link(from)?, to) }
    if !m.is_dir() { return if m.is_file() { fs::copy(from, to).map(|_| ()) } else { Ok(()) } }
    // List first: when copying a folder into itself, the copy must not be copied again.
    let names = fs::read_dir(from)?.map(|e| Ok(e?.path())).collect::<io::Result<Vec<_>>>()?;
    fs::create_dir(to)?;
    for p in names { if !to.starts_with(&p) { copy_tree(&p, &to.join(p.file_name().unwrap_or_default()))? } }
    Ok(())
}

/// True when `dir` is `path` or somewhere below it, whatever links lead there.
fn inside(dir: &Path, path: &Path) -> bool {
    match (dir.canonicalize(), path.canonicalize()) { (Ok(d), Ok(p)) => path.symlink_metadata().is_ok_and(|m| m.is_dir()) && d.starts_with(p), _ => false }
}

fn move_tree(from: &Path, to: &Path) -> io::Result<()> {
    match fs::rename(from, to) {
        // Another file system: the original may only go once the copy is safely on the disk.
        Err(e) if e.raw_os_error() == Some(libc::EXDEV) => copy_and_remove(from, to),
        r => r,
    }
}
fn copy_and_remove(from: &Path, to: &Path) -> io::Result<()> {
    copy_tree(from, to)?;
    unsafe { libc::sync() }
    if fs::symlink_metadata(from)?.is_dir() { fs::remove_dir_all(from) } else { fs::remove_file(from) }
}

impl Files {
    pub fn new(path: Option<PathBuf>) -> Self {
        let mut f = Files { dir: path.unwrap_or_else(home), back: vec![], list: vec![], sel: None, scroll: 0, grid: true, hidden: false, ask: None, error: None, job: None, loading: None, stamp: None, w: 780, h: 460, places: places() };
        f.reload();
        f
    }
    fn reload(&mut self) {
        self.places = places();
        let (dir, hidden) = (self.dir.clone(), self.hidden);
        if is_remote(&dir) { self.loading = Some(Job::start(move || read(&dir, hidden))); return }
        self.loading = None;
        self.stamp = fs::metadata(&self.dir).and_then(|m| m.modified()).ok();
        self.loaded(read(&dir, hidden));
    }
    fn loaded(&mut self, l: Loaded) {
        let keep = self.sel.and_then(|i| self.list.get(i)).map(|e| e.name.clone());
        self.error = None;
        self.list = l.unwrap_or_else(|e| { self.error = Some(trf("Folder tidak bisa dibuka: {}", e)); vec![] });
        self.sel = keep.and_then(|k| self.list.iter().position(|e| e.name == k));
        self.clamp();
    }
    /// Change something: at once here, and in the background on another computer.
    fn work(&mut self, what: &'static str, cx: &mut Cx, f: impl FnOnce() -> io::Result<()> + Send + 'static) {
        if !is_remote(&self.dir) { let r = f(); return self.result(r, what, cx) }
        if self.job.is_some() { return cx.toast(tr("Tunggu sampai pekerjaan sebelumnya selesai.")) }
        self.job = Some((what, Job::start(f)));
    }
    fn finish(&mut self, cx: &mut Cx) -> bool {
        let list = self.loading.as_ref().and_then(|j| j.take());
        let done = self.job.as_ref().and_then(|j| j.1.take());
        if list.is_none() && done.is_none() { return false }
        if let Some(l) = list { self.loading = None; self.loaded(l) }
        if let (Some(r), Some((what, _))) = (done, self.job.as_ref()) { let what = *what; self.job = None; self.result(r, what, cx) }
        true
    }
    /// Let go of a network folder.
    fn eject(&mut self, p: PathBuf, cx: &mut Cx) {
        if self.job.is_some() { return cx.toast(tr("Tunggu sampai pekerjaan sebelumnya selesai.")) }
        if self.dir.starts_with(&p) { self.go(home(), false) }
        self.back.retain(|b| !b.starts_with(&p));
        self.job = Some(("Folder tidak bisa dilepas: {}", Job::start(move || { let s = smb(&["umount", &p.to_string_lossy()], ""); if s.code == 0 { Ok(()) } else { Err(io::Error::other(s.err)) } })));
    }
    fn go(&mut self, d: PathBuf, remember: bool) {
        let old = std::mem::replace(&mut self.dir, d);
        if remember && old != self.dir { self.back.push(old) }
        self.sel = None; self.scroll = 0; self.ask = None;
        // Nothing of the old folder may stay while the new one is on its way.
        if is_remote(&self.dir) { self.list.clear(); self.error = None }
        self.reload();
    }
    fn cols(&self) -> i32 { ((self.w - SIDE - 16) / CW).max(1) }
    fn clamp(&mut self) {
        let n = self.list.len() as i32;
        let total = if self.grid { (n + self.cols() - 1) / self.cols() * CH } else { n * ROW + 26 };
        self.scroll = self.scroll.clamp(0, (total + 16 - (self.h - TOP)).max(0));
    }
    fn cell(&self, i: usize) -> Rect {
        let i = i as i32;
        if self.grid { rect(SIDE + 10 + i % self.cols() * CW, TOP + 8 + i / self.cols() * CH - self.scroll, CW, CH) }
        else { rect(SIDE + 8, TOP + 30 + i * ROW - self.scroll, self.w - SIDE - 16, ROW) }
    }
    fn reveal(&mut self) {
        if let Some(i) = self.sel {
            let r = self.cell(i);
            if r.y < TOP { self.scroll -= TOP + 8 - r.y } else if r.bottom() > self.h { self.scroll += r.bottom() - self.h + 8 }
            self.clamp();
        }
    }
    fn selected(&self) -> Option<PathBuf> { self.sel.and_then(|i| self.list.get(i)).map(|e| self.dir.join(&e.name)) }
    fn activate(&mut self, cx: &mut Cx) {
        let Some(e) = self.sel.and_then(|i| self.list.get(i)) else { return };
        let p = self.dir.join(&e.name);
        if e.dir { self.go(p, true) } else { cx.actions.push(Action::Open(crate::programs::opener(&p), Some(p))) }
    }
    fn result(&mut self, r: io::Result<()>, what: &'static str, cx: &mut Cx) { if let Err(e) = r { cx.toast(trf(what, e)) } self.reload() }
    fn answer(&mut self, cx: &mut Cx) {
        let valid = |s: &str| !s.trim().is_empty() && !s.contains('/') && s != "." && s != "..";
        match self.ask.take() {
            Some(Ask::Rename { from, text }) if text != from => {
                // rename() would silently replace an existing file.
                if !valid(&text) { cx.toast(tr("Nama tidak valid.")) }
                else if text.to_lowercase() != from.to_lowercase() && self.list.iter().any(|e| e.name == text) { cx.toast(tr("Nama itu sudah dipakai.")) }
                else {
                    let (old, to, taken) = (self.dir.join(&from), self.dir.join(&text), tr("Nama itu sudah dipakai."));
                    self.work("Ganti nama gagal: {}", cx, move || if text.to_lowercase() != from.to_lowercase() && to.symlink_metadata().is_ok() { Err(io::Error::other(taken)) } else { fs::rename(old, to) })
                }
            }
            Some(Ask::NewFolder(t)) => if valid(&t) { let p = self.dir.join(t); self.work("Buat folder gagal: {}", cx, move || fs::create_dir(p)) } else { cx.toast(tr("Nama tidak valid.")) },
            Some(Ask::Remove(p)) => { self.sel = None; self.work("Hapus gagal: {}", cx, move || remove(&p)) }
            Some(Ask::EmptyTrash) => {
                let mut r = Ok(());
                for e in fs::read_dir(trash()).into_iter().flatten().flatten() {
                    let one = remove(&e.path());
                    if one.is_err() { r = one }
                }
                self.result(r, "Kosongkan tong sampah gagal: {}", cx)
            }
            _ => {}
        }
    }
    fn bar(&self) -> Rect { rect(SIDE + 1, self.h - 50, self.w - SIDE - 1, 50) }
    fn bar_buttons(&self) -> (Rect, Rect) { let b = self.bar(); (rect(b.right() - 196, b.y + 10, 86, 30), rect(b.right() - 102, b.y + 10, 90, 30)) }
}

impl App for Files {
    fn title(&self) -> String {
        self.places.iter().find(|p| p.1 == self.dir).map(|p| p.0.clone()).unwrap_or_else(|| self.dir.file_name().map_or("/".into(), |n| n.to_string_lossy().into_owned()))
    }
    fn menus(&self) -> Vec<Menu> {
        vec![(tr("Ubah"), vec![item(tr("Buka"), Some('o'), 1), item(tr("Folder Baru"), Some('d'), 2), item(tr("Ganti Nama"), Some('r'), 3), separator(), item(tr("Potong"), Some('x'), 11), item(tr("Salin"), Some('c'), 4), item(tr("Tempel"), Some('v'), 5),
                           separator(), item(tr("Pindahkan ke Tong Sampah"), None, 6), item(tr("Kosongkan Tong Sampah…"), None, 7)]),
             (tr("Lihat"), vec![item(tr("Ikon"), Some('1'), 8), item(tr("Daftar"), Some('2'), 9), separator(), item(tr("Berkas Tersembunyi"), Some('h'), 10)])]
    }
    fn command(&mut self, cmd: u32, cx: &mut Cx) -> bool {
        match (cmd, self.selected()) {
            (1, Some(_)) => self.activate(cx),
            (2, _) => self.ask = Some(Ask::NewFolder(tr("Folder Baru").into())),
            (3, Some(_)) => if let Some(e) = self.sel.and_then(|i| self.list.get(i)) { self.ask = Some(Ask::Rename { from: e.name.clone(), text: e.name.clone() }) },
            (4 | 11, Some(p)) => {
                let name = p.file_name().unwrap_or_default().to_string_lossy();
                cx.toast(if cmd == 4 { trf("{} disalin", name) } else { trf("{} siap dipindahkan", name) });
                PICKED.set(Some(Picked { path: p, cut: cmd == 11 }))
            }
            (5, _) => match PICKED.with_borrow(|c| c.clone()) {
                Some(_) if self.job.is_some() => cx.toast(tr("Penyalinan lain masih berjalan.")),
                Some(Picked { path, cut: true }) if path.parent() == Some(&self.dir) => {} // it is here already
                Some(Picked { path, cut: true }) if inside(&self.dir, &path) => cx.toast(tr("Folder tidak bisa dipindahkan ke dalam dirinya sendiri.")),
                Some(Picked { path, cut }) => {
                    let dir = self.dir.clone();
                    if cut { PICKED.set(None) }
                    self.job = Some((if cut { "Pemindahan gagal: {}" } else { "Penyalinan gagal: {}" }, Job::start(move || {
                        let to = free_name(&dir, &path.file_name().unwrap_or_default().to_string_lossy());
                        if cut { move_tree(&path, &to) } else { copy_tree(&path, &to) }
                    })));
                }
                None => cx.toast(tr("Belum ada berkas yang disalin.")),
            },
            (6, Some(p)) => {
                // There is no trash on the other side.
                if is_remote(&p) { self.ask = Some(Ask::Remove(p)); return true }
                if self.dir.starts_with(trash()) { cx.toast(tr("Sudah berada di tong sampah.")); return true }
                let r = fs::create_dir_all(trash()).and_then(|_| fs::rename(&p, free_name(&trash(), &p.file_name().unwrap_or_default().to_string_lossy())));
                self.sel = None;
                self.result(r, "Hapus gagal: {}", cx);
            }
            (7, _) => { let t = trash(); self.go(t, true); self.ask = Some(Ask::EmptyTrash) }
            (8 | 9, _) => { self.grid = cmd == 8; self.clamp() }
            (10, _) => { self.hidden = !self.hidden; self.reload() }
            _ => cx.toast(tr("Pilih berkas dulu.")),
        }
        true
    }
    fn draw(&mut self, c: &mut Canvas) {
        let t = theme();
        c.fill(rect(0, 0, SIDE, c.h), t.panel);
        c.fill(rect(SIDE, 0, 1, c.h), t.line);
        for (i, (n, p)) in self.places.iter().enumerate() {
            let r = rect(10, 12 + i as i32 * 32, SIDE - 20, 28);
            let on = *p == self.dir;
            if on { c.rrect(r, 7, t.accent) }
            icons::folder(c, r.x + 10, r.y + 6, 16);
            let (fg, away) = (if on { 0xffffffff } else { t.text }, is_remote(p));
            c.text_in(rect(r.x + 36, r.y, r.w - 40, r.h), Face::Ui, 13.0, fg, &ellipsize(Face::Ui, 13.0, n, r.w - if away { 62 } else { 40 }));
            if away {
                let (x, y) = (r.right() as f32 - 15.0, r.y as f32 + 13.0);
                for (x0, y0, x1, y1) in [(-5.0, 1.0, 0.0, -4.5), (0.0, -4.5, 5.0, 1.0), (-5.0, 5.0, 5.0, 5.0)] { c.line(x + x0, y + y0, x + x1, y + y1, 1.8, fg) }
            }
        }
        // Toolbar: back, up, path
        for (i, on) in [!self.back.is_empty(), self.dir.parent().is_some()].into_iter().enumerate() {
            let (x, y, col) = (SIDE as f32 + 26.0 + 32.0 * i as f32, TOP as f32 / 2.0, if on { t.text } else { t.line });
            if i == 0 { c.line(x + 3.0, y - 6.0, x - 3.0, y, 2.0, col); c.line(x - 3.0, y, x + 3.0, y + 6.0, 2.0, col) }
            else { c.line(x - 6.0, y + 3.0, x, y - 3.0, 2.0, col); c.line(x, y - 3.0, x + 6.0, y + 3.0, 2.0, col) }
        }
        let busy = if self.job.is_some() { tr("Sebentar…") } else { "" };
        let bw = text_width(Face::Ui, 13.0, busy);
        c.text_in(rect(c.w - bw - 16, 0, bw + 4, TOP), Face::Ui, 13.0, t.accent, busy);
        c.text_in(rect(SIDE + 84, 0, c.w - SIDE - 110 - bw, TOP), Face::Ui, 13.0, t.dim, &ellipsize(Face::Ui, 13.0, &self.dir.to_string_lossy(), c.w - SIDE - 110 - bw));
        c.fill(rect(SIDE, TOP - 1, c.w - SIDE, 1), t.line);
        let old = c.push_clip(rect(SIDE + 1, TOP, c.w - SIDE - 1, c.h - TOP));
        if !self.grid && !self.list.is_empty() {
            let y = TOP + 8 - self.scroll;
            for (x, n) in [(SIDE + 46, tr("Nama")), (c.w - 250, tr("Ukuran")), (c.w - 150, tr("Diubah"))] { c.text(x, y, Face::Bold, 12.0, t.dim, n); }
        }
        for (i, e) in self.list.iter().enumerate() {
            let r = self.cell(i);
            if r.bottom() < TOP || r.y > c.h { continue }
            let on = self.sel == Some(i);
            if self.grid {
                let ic = rect(r.x + (CW - 58) / 2, r.y + 6, 58, 58);
                if on { c.rrect(ic.inset(-5), 9, t.hover) }
                if e.dir { icons::folder(c, ic.x, ic.y, 58) } else { icons::file(c, ic.x, ic.y, 58) }
                let s = ellipsize(Face::Ui, 12.0, &e.name, CW - 14);
                let w = text_width(Face::Ui, 12.0, &s);
                let l = rect(r.x + (CW - w) / 2 - 6, r.y + 74, w + 12, 20);
                if on { c.rrect(l, 5, t.accent) }
                c.text_center(l, Face::Ui, 12.0, if on { 0xffffffff } else { t.text }, &s);
            } else {
                if on { c.rrect(r, 6, t.accent) }
                let (fg, dim) = if on { (0xffffffff, 0xd0ffffff) } else { (t.text, t.dim) };
                if e.dir { icons::folder(c, r.x + 12, r.y + 5, 17) } else { icons::file(c, r.x + 12, r.y + 5, 17) }
                c.text_in(rect(r.x + 38, r.y, c.w - 250 - r.x - 48, ROW), Face::Ui, 13.0, fg, &e.name);
                c.text_in(rect(c.w - 250, r.y, 90, ROW), Face::Ui, 13.0, dim, &if e.dir { tr("Folder").into() } else { human(e.size) });
                let (y, m, d, h, mi, _) = civil(e.mtime);
                c.text_in(rect(c.w - 150, r.y, 136, ROW), Face::Ui, 13.0, dim, &format!("{d:02}/{m:02}/{y} {}", crate::lang::time(h, mi)));
            }
        }
        if let Some(e) = &self.error { c.text_center(rect(SIDE, TOP, c.w - SIDE, c.h - TOP), Face::Ui, 14.0, t.dim, e) }
        else if self.loading.is_some() && self.list.is_empty() { c.text_center(rect(SIDE, TOP, c.w - SIDE, c.h - TOP), Face::Ui, 14.0, t.dim, tr("Memuat…")) }
        else if self.list.is_empty() { c.text_center(rect(SIDE, TOP, c.w - SIDE, c.h - TOP), Face::Ui, 14.0, t.dim, tr("Folder ini kosong")) }
        c.set_clip(old);
        if let Some(a) = &self.ask {
            let b = self.bar();
            c.fill(b, t.bar);
            c.fill(rect(b.x, b.y, b.w, 1), t.line);
            let (no, yes) = self.bar_buttons();
            let gone;
            let (label, text, ok) = match a {
                Ask::Remove(p) => { gone = trf("Hapus permanen {}?", ellipsize(Face::Ui, 13.0, &p.file_name().unwrap_or_default().to_string_lossy(), 150)); (gone.as_str(), None, tr("Hapus")) }
                Ask::Rename { text, .. } => (tr("Nama baru"), Some(text), tr("Ganti")), Ask::NewFolder(t) => (tr("Nama folder"), Some(t), tr("Buat")),
                Ask::EmptyTrash => (tr("Hapus permanen semua isi tong sampah?"), None, tr("Hapus")),
            };
            c.text_in(rect(b.x + 14, b.y, no.x - b.x - 20, b.h), Face::Ui, 13.0, t.text, label);
            if let Some(s) = text {
                let x = b.x + 26 + text_width(Face::Ui, 13.0, label);
                let f = rect(x, b.y + 10, no.x - x - 14, 30);
                c.rrect(f, 6, t.field);
                c.rrect_outline(f, 6, 2.0, t.accent);
                let old = c.push_clip(f.inset(4));
                let w = c.text(f.x + 9, f.y + (f.h - line_height(Face::Ui, 13.0)) / 2, Face::Ui, 13.0, t.text, s);
                c.fill(rect(f.x + 10 + w, f.y + 7, 1, 16), t.accent);
                c.set_clip(old);
            }
            button(c, no, tr("Batal"), false);
            button(c, yes, ok, true);
        }
    }
    fn event(&mut self, e: Event, cx: &mut Cx) -> bool {
        match e {
            Event::Down { x, y, clicks, right, .. } => {
                if self.ask.is_some() && self.bar().contains(x, y) {
                    let (no, yes) = self.bar_buttons();
                    if no.contains(x, y) { self.ask = None } else if yes.contains(x, y) { self.answer(cx) }
                    return true;
                }
                self.ask = None;
                if x < SIDE {
                    if let Some((_, p)) = self.places.get((y - 12).div_euclid(32).max(0) as usize) {
                        let p = p.clone();
                        if is_remote(&p) && x >= SIDE - 36 { self.eject(p, cx); return true }
                        if p.starts_with(home()) { let _ = fs::create_dir_all(&p); }
                        self.go(p, true)
                    }
                } else if y < TOP {
                    if x < SIDE + 42 { if let Some(p) = self.back.pop() { self.go(p, false) } }
                    else if x < SIDE + 76 { if let Some(p) = self.dir.parent() { let p = p.to_path_buf(); self.go(p, true) } }
                } else {
                    self.sel = (0..self.list.len()).find(|i| self.cell(*i).contains(x, y));
                    if right { cx.actions.push(Action::ContextMenu) } else if clicks == 2 { self.activate(cx) }
                }
                true
            }
            Event::Wheel { dy, .. } => { self.scroll -= dy * 48; self.clamp(); true }
            Event::Key { key, .. } if self.ask.is_some() => {
                match (key, self.ask.as_mut()) {
                    (Key::Enter, _) => self.answer(cx),
                    (Key::Esc, _) => self.ask = None,
                    (Key::Backspace, Some(Ask::Rename { text, .. } | Ask::NewFolder(text))) => { text.pop(); }
                    (Key::Char(ch), Some(Ask::Rename { text, .. } | Ask::NewFolder(text))) => text.push(ch),
                    _ => return false,
                }
                true
            }
            Event::Key { key, mods } => {
                let n = self.list.len();
                let step = |d: i32, s: Option<usize>| if n == 0 { None } else { Some(s.map_or(0, |i| (i as i32 + d).clamp(0, n as i32 - 1) as usize)) };
                let row = if self.grid { self.cols() } else { 1 };
                match key {
                    Key::Enter => self.activate(cx),
                    Key::Backspace if mods.cmd => return self.command(6, cx),
                    Key::Delete => return self.command(6, cx),
                    Key::Char(c) if mods.ctrl => match c.to_ascii_lowercase() { 'c' => return self.command(4, cx), 'x' => return self.command(11, cx), 'v' => return self.command(5, cx), _ => return false },
                    Key::Backspace => if let Some(p) = self.dir.parent() { let p = p.to_path_buf(); self.go(p, true) },
                    Key::Left => self.sel = step(-1, self.sel), Key::Right => self.sel = step(1, self.sel),
                    Key::Up => self.sel = step(-row, self.sel), Key::Down => self.sel = step(row, self.sel),
                    Key::Char(c) if !mods.cmd && !mods.ctrl => self.sel = self.list.iter().position(|e| e.name.to_lowercase().starts_with(c.to_ascii_lowercase())).or(self.sel),
                    _ => return false,
                }
                self.reveal();
                true
            }
            _ => false,
        }
    }
    fn resized(&mut self, w: i32, h: i32) { self.w = w; self.h = h; self.clamp() }
    fn tick(&mut self) -> bool {
        let places = places();
        if places != self.places { self.places = places; return true }
        if is_remote(&self.dir) { return false }
        let now = fs::metadata(&self.dir).and_then(|m| m.modified()).ok();
        if now != self.stamp { self.reload(); return true }
        false
    }
    fn fd(&self) -> Option<i32> { self.loading.as_ref().and_then(|j| j.fd()).or_else(|| self.job.as_ref().and_then(|j| j.1.fd())) }
    fn readable(&mut self, cx: &mut Cx) -> bool { self.finish(cx) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn copies_and_free_names() {
        let d = std::env::temp_dir().join(format!("amr-files-{}", std::process::id()));
        fs::create_dir_all(d.join("a/b")).unwrap();
        fs::write(d.join("a/b/x.txt"), "hi").unwrap();
        assert_eq!(free_name(&d.join("a/b"), "x.txt"), d.join("a/b/x 2.txt"));
        assert_eq!(free_name(&d, "new"), d.join("new"));
        copy_tree(&d.join("a"), &d.join("a/copy")).unwrap(); // into itself: must end
        assert_eq!(fs::read_to_string(d.join("a/copy/b/x.txt")).unwrap(), "hi");
        assert!(!d.join("a/copy/copy").exists());
        std::os::unix::fs::symlink(d.join("a/b"), d.join("link")).unwrap();
        assert!(inside(&d.join("a"), &d.join("a")) && inside(&d.join("link"), &d.join("a")) && !inside(&d, &d.join("a")));
        // Both ways of moving: within a file system, and to another one.
        move_tree(&d.join("a/copy"), &d.join("moved")).unwrap();
        copy_and_remove(&d.join("moved"), &d.join("again")).unwrap();
        copy_and_remove(&d.join("link"), &d.join("link 2")).unwrap();
        assert!(!d.join("a/copy").exists() && !d.join("moved").exists() && d.join("a/b/x.txt").exists());
        assert_eq!(fs::read_to_string(d.join("again/b/x.txt")).unwrap(), "hi");
        // A copy that fails leaves the original alone.
        assert!(copy_and_remove(&d.join("again"), &d.join("missing/again")).is_err() && d.join("again/b/x.txt").exists());
        fs::remove_dir_all(d).unwrap();
    }
}
