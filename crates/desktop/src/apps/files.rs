use crate::{app::*, gfx::*, icons};
use std::cell::RefCell;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

struct Entry { name: String, dir: bool, size: u64, mtime: i64 }
/// A copy or a move on its way, with the text for when it fails.
type Job = (std::thread::JoinHandle<io::Result<()>>, &'static str);
enum Ask { Rename { from: String, text: String }, NewFolder(String), EmptyTrash }

pub struct Files {
    dir: PathBuf, back: Vec<PathBuf>, list: Vec<Entry>, sel: Option<usize>, scroll: i32, grid: bool, hidden: bool, ask: Option<Ask>,
    error: Option<String>, job: Option<Job>, stamp: Option<std::time::SystemTime>, w: i32, h: i32, places: Vec<(&'static str, PathBuf)>,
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
        let h = home();
        let places = vec![("Beranda", h.clone()), ("Dokumen", h.join("Dokumen")), ("Unduhan", h.join("Unduhan")), ("Tong Sampah", trash()), ("Sistem", "/".into())];
        let mut f = Files { dir: path.unwrap_or(h), back: vec![], list: vec![], sel: None, scroll: 0, grid: true, hidden: false, ask: None, error: None, job: None, stamp: None, w: 780, h: 460, places };
        f.reload();
        f
    }
    fn reload(&mut self) {
        let keep = self.sel.and_then(|i| self.list.get(i)).map(|e| e.name.clone());
        self.stamp = fs::metadata(&self.dir).and_then(|m| m.modified()).ok();
        self.error = None;
        self.list = match fs::read_dir(&self.dir) {
            Ok(d) => d.flatten().filter_map(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                if name.starts_with('.') && !self.hidden { return None }
                let m = fs::metadata(e.path()).or_else(|_| e.metadata()).ok()?;
                let mtime = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs() as i64);
                Some(Entry { name, dir: m.is_dir(), size: m.len(), mtime })
            }).collect(),
            Err(e) => { self.error = Some(trf("Folder tidak bisa dibuka: {}", e)); vec![] }
        };
        self.list.sort_by_key(|e| (!e.dir, e.name.to_lowercase()));
        self.sel = keep.and_then(|k| self.list.iter().position(|e| e.name == k));
        self.clamp();
    }
    fn go(&mut self, d: PathBuf, remember: bool) {
        let old = std::mem::replace(&mut self.dir, d);
        if remember && old != self.dir { self.back.push(old) }
        self.sel = None; self.scroll = 0; self.ask = None;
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
        if e.dir { self.go(p, true) } else { cx.actions.push(Action::Open(AppKind::Editor, Some(p))) }
    }
    fn result(&mut self, r: io::Result<()>, what: &'static str, cx: &mut Cx) { if let Err(e) = r { cx.toast(trf(what, e)) } self.reload() }
    fn answer(&mut self, cx: &mut Cx) {
        let valid = |s: &str| !s.trim().is_empty() && !s.contains('/') && s != "." && s != "..";
        match self.ask.take() {
            Some(Ask::Rename { from, text }) if text != from => {
                let to = self.dir.join(&text);
                // rename() would silently replace an existing file.
                if !valid(&text) { cx.toast(tr("Nama tidak valid.")) }
                else if to.symlink_metadata().is_ok() && text.to_lowercase() != from.to_lowercase() { cx.toast(tr("Nama itu sudah dipakai.")) }
                else { let r = fs::rename(self.dir.join(from), to); self.result(r, "Ganti nama gagal: {}", cx) }
            }
            Some(Ask::NewFolder(t)) => if valid(&t) { let r = fs::create_dir(self.dir.join(t)); self.result(r, "Buat folder gagal: {}", cx) } else { cx.toast(tr("Nama tidak valid.")) },
            Some(Ask::EmptyTrash) => {
                let mut r = Ok(());
                for e in fs::read_dir(trash()).into_iter().flatten().flatten() {
                    let one = if e.file_type().is_ok_and(|t| t.is_dir()) { fs::remove_dir_all(e.path()) } else { fs::remove_file(e.path()) };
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
        self.places.iter().find(|p| p.1 == self.dir).map(|p| tr(p.0).to_string()).unwrap_or_else(|| self.dir.file_name().map_or("/".into(), |n| n.to_string_lossy().into_owned()))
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
                    let to = free_name(&self.dir, &path.file_name().unwrap_or_default().to_string_lossy());
                    self.job = Some(if cut {
                        PICKED.set(None);
                        (std::thread::spawn(move || move_tree(&path, &to)), "Pemindahan gagal: {}")
                    } else { (std::thread::spawn(move || copy_tree(&path, &to)), "Penyalinan gagal: {}") });
                }
                None => cx.toast(tr("Belum ada berkas yang disalin.")),
            },
            (6, Some(p)) => {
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
            c.text_in(rect(r.x + 36, r.y, r.w - 40, r.h), Face::Ui, 13.0, if on { 0xffffffff } else { t.text }, tr(n));
        }
        // Toolbar: back, up, path
        for (i, on) in [!self.back.is_empty(), self.dir.parent().is_some()].into_iter().enumerate() {
            let (x, y, col) = (SIDE as f32 + 26.0 + 32.0 * i as f32, TOP as f32 / 2.0, if on { t.text } else { t.line });
            if i == 0 { c.line(x + 3.0, y - 6.0, x - 3.0, y, 2.0, col); c.line(x - 3.0, y, x + 3.0, y + 6.0, 2.0, col) }
            else { c.line(x - 6.0, y + 3.0, x, y - 3.0, 2.0, col); c.line(x, y - 3.0, x + 6.0, y + 3.0, 2.0, col) }
        }
        c.text_in(rect(SIDE + 84, 0, c.w - SIDE - 100, TOP), Face::Ui, 13.0, t.dim, &self.dir.to_string_lossy());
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
        else if self.list.is_empty() { c.text_center(rect(SIDE, TOP, c.w - SIDE, c.h - TOP), Face::Ui, 14.0, t.dim, tr("Folder ini kosong")) }
        c.set_clip(old);
        if let Some(a) = &self.ask {
            let b = self.bar();
            c.fill(b, t.bar);
            c.fill(rect(b.x, b.y, b.w, 1), t.line);
            let (no, yes) = self.bar_buttons();
            let (label, text, ok) = match a {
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
                    if let Some((_, p)) = self.places.get((y - 12).div_euclid(32).max(0) as usize) { let p = p.clone(); if p != Path::new("/") { let _ = fs::create_dir_all(&p); } self.go(p, true) }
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
        if self.job.as_ref().is_some_and(|j| j.0.is_finished()) {
            let (job, failed) = self.job.take().unwrap();
            let r = job.join();
            self.reload();
            if let Ok(Err(e)) = r { self.error = Some(trf(failed, e)) }
            return true;
        }
        let now = fs::metadata(&self.dir).and_then(|m| m.modified()).ok();
        if now != self.stamp { self.reload(); return true }
        false
    }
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
