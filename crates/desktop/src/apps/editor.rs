// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

use crate::{app::*, gfx::*, siger};
use std::path::PathBuf;

type Pos = (usize, usize); // line, column in chars
enum Sheet { SaveAs(String), Closing }

pub struct Editor {
    path: Option<PathBuf>, lines: Vec<String>, cur: Pos, anchor: Option<Pos>, scroll: (i32, i32), saved: bool, undo: Vec<(Vec<String>, Pos)>, redo: Vec<(Vec<String>, Pos)>,
    typing: bool, sheet: Option<Sheet>, close_after: bool, w: i32, h: i32,
}

const SIZE: f32 = 14.0;
const LH: i32 = 21;
const LEFT: i32 = 18;
const TOP: i32 = 12;

fn byte(s: &str, col: usize) -> usize { s.char_indices().nth(col).map_or(s.len(), |(i, _)| i) }
fn len(s: &str) -> usize { s.chars().count() }

impl Editor {
    pub fn open(path: Option<PathBuf>) -> Result<Self, String> {
        let text = match &path {
            None => String::new(),
            Some(p) => {
                let m = std::fs::metadata(p).map_err(|e| trf("Berkas tidak bisa dibuka: {}", e))?;
                if !m.is_file() && !p.starts_with("/proc") && !p.starts_with("/sys") { return Err(tr("Itu bukan berkas biasa.").into()) }
                if m.len() > 8 << 20 { return Err(tr("Berkas lebih dari 8 MB, terlalu besar untuk editor ini.").into()) }
                String::from_utf8(std::fs::read(p).map_err(|e| trf("Berkas tidak bisa dibuka: {}", e))?).map_err(|_| tr("Ini bukan berkas teks.").to_string())?
            }
        };
        Ok(Self::with_text(path, &text))
    }
    fn with_text(path: Option<PathBuf>, text: &str) -> Self {
        Editor { path, lines: text.split('\n').map(String::from).collect(), cur: (0, 0), anchor: None, scroll: (0, 0), saved: true, undo: vec![], redo: vec![], typing: false, sheet: None, close_after: false, w: 720, h: 500 }
    }
    fn selection(&self) -> Option<(Pos, Pos)> { self.anchor.filter(|a| *a != self.cur).map(|a| (a.min(self.cur), a.max(self.cur))) }
    fn selected(&self) -> String {
        let Some((a, b)) = self.selection() else { return String::new() };
        if a.0 == b.0 { let l = &self.lines[a.0]; return l[byte(l, a.1)..byte(l, b.1)].to_string() }
        let mut s = self.lines[a.0][byte(&self.lines[a.0], a.1)..].to_string();
        for l in &self.lines[a.0 + 1..b.0] { s.push('\n'); s.push_str(l) }
        s + "\n" + &self.lines[b.0][..byte(&self.lines[b.0], b.1)]
    }
    /// Remember the text before a change; a run of typing counts as one change.
    fn snapshot(&mut self, typing: bool) {
        if !(typing && self.typing) { self.undo.push((self.lines.clone(), self.cur)); if self.undo.len() > 100 { self.undo.remove(0); } }
        self.typing = typing;
        self.redo.clear();
        self.saved = false;
    }
    fn delete_selection(&mut self) -> bool {
        let Some((a, b)) = self.selection() else { self.anchor = None; return false };
        let tail = self.lines[b.0][byte(&self.lines[b.0], b.1)..].to_string();
        let i = byte(&self.lines[a.0], a.1);
        self.lines[a.0].truncate(i);
        self.lines[a.0].push_str(&tail);
        self.lines.drain(a.0 + 1..=b.0);
        self.cur = a;
        self.anchor = None;
        true
    }
    fn insert(&mut self, s: &str, typing: bool) {
        self.snapshot(typing && self.selection().is_none());
        self.delete_selection();
        let (l, c) = self.cur;
        let i = byte(&self.lines[l], c);
        let tail = self.lines[l].split_off(i);
        let mut parts = s.split('\n');
        self.lines[l].push_str(parts.next().unwrap_or(""));
        let rest: Vec<String> = parts.map(String::from).collect();
        let n = l + rest.len();
        self.lines.splice(l + 1..l + 1, rest);
        self.cur = (n, len(&self.lines[n]));
        self.lines[n].push_str(&tail);
    }
    fn erase(&mut self, forward: bool) {
        if self.selection().is_none() {
            let to = if forward { self.right(self.cur) } else { self.left(self.cur) };
            if to == self.cur { return }
            self.snapshot(true);
            self.anchor = Some(to);
        } else { self.snapshot(false) }
        self.delete_selection();
    }
    fn left(&self, p: Pos) -> Pos { if p.1 > 0 { (p.0, p.1 - 1) } else if p.0 > 0 { (p.0 - 1, len(&self.lines[p.0 - 1])) } else { p } }
    fn right(&self, p: Pos) -> Pos { if p.1 < len(&self.lines[p.0]) { (p.0, p.1 + 1) } else if p.0 + 1 < self.lines.len() { (p.0 + 1, 0) } else { p } }
    fn vertical(&self, d: i32) -> Pos {
        let l = (self.cur.0 as i32 + d).clamp(0, self.lines.len() as i32 - 1) as usize;
        (l, self.cur.1.min(len(&self.lines[l])))
    }
    fn swap(&mut self, back: bool) {
        let (from, to) = if back { (&mut self.undo, &mut self.redo) } else { (&mut self.redo, &mut self.undo) };
        if let Some((l, c)) = from.pop() {
            to.push((std::mem::replace(&mut self.lines, l), self.cur));
            self.cur = c; self.anchor = None; self.typing = false; self.saved = false;
        }
    }
    fn save(&mut self, cx: &mut Cx) {
        let Some(p) = self.path.clone() else { self.sheet = Some(Sheet::SaveAs(format!("{}.txt", tr("Tanpa Judul")))); return };
        match write_atomic(&p, self.lines.join("\n").as_bytes()) {
            Ok(()) => { self.saved = true; self.sheet = None; if self.close_after { cx.close() } else { cx.toast(tr("Tersimpan")) } }
            Err(e) => { self.close_after = false; self.sheet = None; cx.toast(trf("Gagal menyimpan: {}", e)) }
        }
    }
    fn save_as(&mut self, name: &str, cx: &mut Cx) {
        let p = if name.starts_with('/') { PathBuf::from(name) } else { home().join("Dokumen").join(name) };
        if name.trim().is_empty() || name.ends_with('/') { return cx.toast(tr("Nama tidak valid.")) }
        if p.exists() { return cx.toast(tr("Nama itu sudah dipakai. Pilih nama lain.")) }
        self.path = Some(p);
        self.save(cx);
        if !self.saved { self.path = None }
    }
    fn cw() -> f32 { char_advance(Face::Mono, SIZE) }
    fn at(&self, x: i32, y: i32) -> Pos {
        let l = ((y - TOP + self.scroll.1).div_euclid(LH)).clamp(0, self.lines.len() as i32 - 1) as usize;
        (l, (((x - LEFT + self.scroll.0) as f32 / Self::cw()).round().max(0.0) as usize).min(len(&self.lines[l])))
    }
    fn clamp(&mut self) { self.scroll.1 = self.scroll.1.clamp(0, (self.lines.len() as i32 * LH + 2 * TOP - self.h).max(0)); self.scroll.0 = self.scroll.0.max(0) }
    fn reveal(&mut self) {
        let (x, y) = ((self.cur.1 as f32 * Self::cw()) as i32, self.cur.0 as i32 * LH);
        self.scroll.1 = self.scroll.1.min(y).max(y + LH + 2 * TOP - self.h);
        self.scroll.0 = self.scroll.0.min(x).max(x + 2 * LEFT + 10 - self.w);
        self.clamp();
    }
    fn sheet_rect(&self) -> Rect { rect((self.w - 440) / 2, ((self.h - 150) / 3).max(siger::ABOVE + 6), 440, 146) }
    fn sheet_buttons(&self) -> [Rect; 3] { let r = self.sheet_rect(); let y = r.bottom() - 46; [rect(r.x + 20, y, 150, 30), rect(r.right() - 234, y, 100, 30), rect(r.right() - 124, y, 104, 30)] }
    fn sheet_ok(&mut self, cx: &mut Cx) {
        match self.sheet.take() {
            Some(Sheet::SaveAs(n)) => { self.sheet = None; self.save_as(&n, cx); if !self.saved { self.sheet = Some(Sheet::SaveAs(n)) } }
            Some(Sheet::Closing) => { self.close_after = true; self.save(cx) }
            None => {}
        }
    }
}

impl App for Editor {
    fn title(&self) -> String {
        let n = self.path.as_ref().and_then(|p| p.file_name()).map_or(tr("Tanpa Judul").into(), |n| n.to_string_lossy().into_owned());
        if self.saved { n } else { trf("{} (diubah)", n) }
    }
    fn menus(&self) -> Vec<Menu> {
        vec![(tr("Berkas"), vec![item(tr("Simpan"), Some('s'), 1)]),
             (tr("Ubah"), vec![item(tr("Urungkan"), Some('z'), 2), item(tr("Ulangi"), Some('y'), 3), separator(), item(tr("Potong"), Some('x'), 4), item(tr("Salin"), Some('c'), 5), item(tr("Tempel"), Some('v'), 6), item(tr("Pilih Semua"), Some('a'), 7)])]
    }
    fn command(&mut self, cmd: u32, cx: &mut Cx) -> bool {
        if self.sheet.is_some() { return false }
        match cmd {
            1 => self.save(cx), 2 => self.swap(true), 3 => self.swap(false),
            4 | 5 => if self.selection().is_some() { *cx.clipboard = self.selected(); if cmd == 4 { self.snapshot(false); self.delete_selection(); } },
            6 => { let s = cx.clipboard.clone(); if !s.is_empty() { self.insert(&s, false) } }
            7 => { let n = self.lines.len() - 1; self.anchor = Some((0, 0)); self.cur = (n, len(&self.lines[n])); return true }
            _ => {}
        }
        self.reveal();
        true
    }
    fn draw(&mut self, c: &mut Canvas) {
        let t = theme();
        let cw = Self::cw();
        let sel = self.selection();
        let x0 = LEFT - self.scroll.0;
        let first = (self.scroll.1 / LH) as usize;
        for l in first..self.lines.len().min(first + (c.h / LH) as usize + 2) {
            let y = TOP + l as i32 * LH - self.scroll.1;
            if let Some((a, b)) = sel { if l >= a.0 && l <= b.0 {
                let s = if l == a.0 { a.1 } else { 0 };
                let e = if l == b.0 { b.1 } else { len(&self.lines[l]) + 1 };
                c.fill(rect(x0 + (s as f32 * cw) as i32, y, ((e - s) as f32 * cw) as i32, LH), with_alpha(t.accent, 80));
            } }
            // Only the visible columns: one enormous line must not stall the desktop.
            let skip = (self.scroll.0 as f32 / cw) as usize;
            let vis: String = self.lines[l].chars().skip(skip).take((c.w as f32 / cw) as usize + 2).map(|c| if c == '\t' || c == '\r' { ' ' } else { c }).collect();
            c.text(x0 + (skip as f32 * cw).round() as i32, y + 1, Face::Mono, SIZE, t.text, &vis);
            if l == self.cur.0 && self.sheet.is_none() { c.fill(rect(x0 + (self.cur.1 as f32 * cw) as i32, y + 1, 2, LH - 2), t.accent) }
        }
        let total = self.lines.len() as i32 * LH + 2 * TOP;
        if total > c.h { let h = (c.h * c.h / total).max(30); c.rrect(rect(c.w - 9, (c.h - h) * self.scroll.1 / (total - c.h), 5, h), 2, with_alpha(t.dim, 110)) }
        if let Some(s) = &self.sheet {
            c.fill(c.bounds(), 0x30000000);
            let r = self.sheet_rect();
            siger::dialog(c, r);
            let y = r.y + siger::HEAD;
            let b = self.sheet_buttons();
            match s {
                Sheet::SaveAs(n) => {
                    c.text_center(rect(r.x + 20, y - 6, r.w - 40, 20), Face::Ui, 13.0, t.text, tr("Simpan di folder Dokumen dengan nama"));
                    let f = rect(r.x + 20, y + 20, r.w - 40, 30);
                    c.rrect(f, 6, t.field); c.rrect_outline(f, 6, 2.0, t.accent);
                    let old = c.push_clip(f.inset(4));
                    let w = c.text(f.x + 9, f.y + 7, Face::Ui, 13.0, t.text, n);
                    c.fill(rect(f.x + 10 + w, f.y + 7, 1, 16), t.accent);
                    c.set_clip(old);
                }
                Sheet::Closing => {
                    c.text_center(rect(r.x + 20, y, r.w - 40, 22), Face::Bold, 15.0, t.text, tr("Simpan perubahan sebelum menutup?"));
                    c.text_center(rect(r.x + 20, y + 26, r.w - 40, 20), Face::Ui, 13.0, t.dim, tr("Perubahan yang tidak disimpan akan hilang."));
                    button(c, b[0], tr("Jangan Simpan"), false);
                }
            }
            button(c, b[1], tr("Batal"), false);
            button(c, b[2], tr("Simpan"), true);
        }
    }
    fn event(&mut self, e: Event, cx: &mut Cx) -> bool {
        if self.sheet.is_some() {
            match e {
                Event::Down { x, y, .. } => {
                    let b = self.sheet_buttons();
                    if b[2].contains(x, y) { self.sheet_ok(cx) }
                    else if b[1].contains(x, y) { self.sheet = None; self.close_after = false }
                    else if b[0].contains(x, y) && matches!(self.sheet, Some(Sheet::Closing)) { self.saved = true; cx.close() }
                }
                Event::Key { key, .. } => match (key, &mut self.sheet) {
                    (Key::Enter, _) => self.sheet_ok(cx),
                    (Key::Esc, _) => { self.sheet = None; self.close_after = false }
                    (Key::Backspace, Some(Sheet::SaveAs(n))) => { n.pop(); }
                    (Key::Char(ch), Some(Sheet::SaveAs(n))) => n.push(ch),
                    _ => return false,
                },
                _ => return false,
            }
            return true;
        }
        match e {
            Event::Down { x, y, clicks, mods, .. } => {
                let p = self.at(x, y);
                self.typing = false;
                if clicks == 2 {
                    let l: Vec<char> = self.lines[p.0].chars().collect();
                    let word = |c: char| c.is_alphanumeric() || c == '_';
                    let (mut a, mut b) = (p.1.min(l.len()), p.1.min(l.len()));
                    while a > 0 && word(l[a - 1]) { a -= 1 }
                    while b < l.len() && word(l[b]) { b += 1 }
                    self.anchor = Some((p.0, a)); self.cur = (p.0, b);
                } else {
                    if !mods.shift { self.anchor = Some(p) } else if self.anchor.is_none() { self.anchor = Some(self.cur) }
                    self.cur = p;
                }
            }
            Event::Move { x, y, held: true } => { self.cur = self.at(x, y); self.reveal() }
            Event::Wheel { dy, .. } => { self.scroll.1 -= dy * 3 * LH; self.clamp() }
            Event::Key { key, mods } => {
                let page = (self.h / LH - 1).max(1);
                let end = |l: usize| (l, len(&self.lines[l]));
                let to = match key {
                    Key::Left if mods.cmd => (self.cur.0, 0), Key::Right if mods.cmd => end(self.cur.0),
                    Key::Up if mods.cmd => (0, 0), Key::Down if mods.cmd => end(self.lines.len() - 1),
                    Key::Left => self.left(self.cur), Key::Right => self.right(self.cur), Key::Up => self.vertical(-1), Key::Down => self.vertical(1),
                    Key::PgUp => self.vertical(-page), Key::PgDn => self.vertical(page), Key::Home => (self.cur.0, 0), Key::End => end(self.cur.0),
                    _ => {
                        match key {
                            Key::Char(c) if !mods.cmd && !mods.ctrl => self.insert(c.encode_utf8(&mut [0; 4]), true),
                            Key::Enter => { let ind: String = self.lines[self.cur.0].chars().take(self.cur.1).take_while(|c| *c == ' ').collect(); self.insert(&format!("\n{ind}"), false) }
                            Key::Tab => self.insert("    ", false),
                            Key::Backspace => self.erase(false), Key::Delete => self.erase(true),
                            _ => return false,
                        }
                        self.reveal();
                        return true;
                    }
                };
                if mods.shift { if self.anchor.is_none() { self.anchor = Some(self.cur) } } else { self.anchor = None }
                self.typing = false;
                self.cur = to;
                self.reveal();
            }
            _ => return false,
        }
        true
    }
    fn resized(&mut self, w: i32, h: i32) { self.w = w; self.h = h; self.clamp() }
    fn may_close(&mut self) -> bool { if self.saved { return true } if self.sheet.is_none() { self.sheet = Some(Sheet::Closing) } false }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn editing() {
        let mut e = Editor::with_text(None, "satu\ndua\ntiga");
        e.cur = (0, 2);
        e.insert("é\nX", false);
        assert_eq!(e.lines, ["saé", "Xtu", "dua", "tiga"]);
        assert_eq!(e.cur, (1, 1));
        e.anchor = Some((0, 2)); e.cur = (2, 1);
        assert_eq!(e.selected(), "é\nXtu\nd");
        e.snapshot(false); e.delete_selection();
        assert_eq!(e.lines, ["saua", "tiga"]);
        e.swap(true); assert_eq!(e.lines.len(), 4);
        e.swap(true); assert_eq!(e.lines, ["satu", "dua", "tiga"]);
        e.swap(false); assert_eq!(e.lines.len(), 4);
        e.cur = (0, 0); e.anchor = None; e.erase(false);
        assert_eq!(e.lines.len(), 4);
        e.cur = (1, 0); e.erase(false);
        assert_eq!(e.lines[0], "saéXtu");
    }
}
