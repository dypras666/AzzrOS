// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! Programs that were installed: what their `.desktop` files say about them, following freedesktop.org.
//! Beyond the standard keys, `X-SigerOS-Size=960x600` gives the first size of the window, and
//! `X-SigerOS-Extensions=abc;` names file types that have no MIME type listed here. Older programs say `X-AzzrOS-`.
use crate::{app::{tr, AppKind}, gfx::Canvas, lang};
use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

pub struct Program {
    pub id: String, names: [&'static str; 6], pub exec: Vec<String>, icon: String, pub size: (i32, i32), pub single_window: bool, extensions: Vec<String>, hidden: bool,
}

/// `AppKind::Ext` holds an index into `all`, so nothing is ever taken out of it; a program that is gone is only marked.
#[derive(Default)]
struct List { all: Vec<(&'static Program, bool)>, stamp: Option<SystemTime> }
thread_local!(static LIST: RefCell<List> = RefCell::default());

/// Where the system's files are: `/`, unless a test says otherwise.
pub fn root() -> PathBuf { std::env::var_os("AZZROS_ROOT").map_or_else(|| "/".into(), PathBuf::from) }
fn dir() -> PathBuf { root().join("usr/share/applications") }

const MIME: &[(&str, &str)] = &[
    ("application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", "xlsx"), ("application/vnd.ms-excel.sheet.macroenabled.12", "xlsm"), ("application/vnd.ms-excel", "xls"),
    ("application/vnd.openxmlformats-officedocument.spreadsheetml.template", "xltx"), ("application/vnd.ms-excel.template.macroenabled.12", "xltm"),
    ("application/vnd.oasis.opendocument.spreadsheet", "ods"), ("application/vnd.oasis.opendocument.spreadsheet-template", "ots"), ("application/vnd.oasis.opendocument.spreadsheet-flat-xml", "fods"),
    ("application/vnd.apple.numbers", "numbers"), ("application/x-iwork-numbers-sffnumbers", "numbers"), ("text/csv", "csv"), ("text/tab-separated-values", "tsv"),
    ("application/vnd.openxmlformats-officedocument.wordprocessingml.document", "docx"), ("application/msword", "doc"), ("application/vnd.oasis.opendocument.text", "odt"), ("application/rtf", "rtf"),
    ("application/vnd.openxmlformats-officedocument.presentationml.presentation", "pptx"), ("application/vnd.ms-powerpoint", "ppt"), ("application/vnd.oasis.opendocument.presentation", "odp"),
    ("application/pdf", "pdf"), ("application/epub+zip", "epub"), ("application/zip", "zip"), ("application/gzip", "gz"), ("application/x-tar", "tar"), ("application/x-7z-compressed", "7z"),
    ("application/vnd.android.package-archive", "apk"), ("application/json", "json"), ("text/html", "html"), ("text/markdown", "md"), ("application/xml", "xml"),
    ("image/png", "png"), ("image/jpeg", "jpg"), ("image/jpeg", "jpeg"), ("image/gif", "gif"), ("image/webp", "webp"), ("image/svg+xml", "svg"), ("image/bmp", "bmp"), ("image/tiff", "tiff"),
    ("audio/mpeg", "mp3"), ("audio/ogg", "ogg"), ("audio/flac", "flac"), ("audio/wav", "wav"), ("audio/x-wav", "wav"), ("audio/mp4", "m4a"),
    ("video/mp4", "mp4"), ("video/x-matroska", "mkv"), ("video/webm", "webm"), ("video/quicktime", "mov"),
];

/// Take a command apart into words, with the quoting the specification allows.
fn words(s: &str) -> Vec<String> {
    let (mut out, mut cur, mut quoted, mut any) = (vec![], String::new(), false, false);
    let mut it = s.chars();
    while let Some(c) = it.next() {
        match c {
            '"' => { quoted = !quoted; any = true }
            '\\' if quoted => cur.extend(it.next()),
            c if c.is_whitespace() && !quoted => if any || !cur.is_empty() { out.push(std::mem::take(&mut cur)); any = false },
            c => cur.push(c),
        }
    }
    if any || !cur.is_empty() { out.push(cur) }
    out
}

fn parse(id: &str, text: &str) -> Option<Program> {
    let entry = text.lines().map(str::trim).skip_while(|l| *l != "[Desktop Entry]").skip(1).take_while(|l| !l.starts_with('['));
    let keys: Vec<(&str, &str)> = entry.filter(|l| !l.starts_with('#')).filter_map(|l| l.split_once('=')).map(|(k, v)| (k.trim_end(), v.trim_start())).collect();
    let get = |k: &str| keys.iter().find(|e| e.0 == k).map(|e| e.1);
    let on = |k: &str| get(k) == Some("true");
    if get("Type")? != "Application" || on("Hidden") { return None }
    let name = get("Name")?;
    // Names live as long as the desktop: a program is looked at again only when it was replaced.
    let names = std::array::from_fn(|i| &*String::leak(get(&format!("Name[{}]", lang::LANGS[i].0)).unwrap_or(name).to_string()));
    let exec = words(get("Exec")?);
    if exec.is_empty() { return None }
    let size = get("X-SigerOS-Size").or_else(|| get("X-AzzrOS-Size")).and_then(|s| s.split_once('x')).and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)))
        .filter(|(w, h): &(i32, i32)| (1..=10_000).contains(w) && (1..=10_000).contains(h)).unwrap_or((800, 540));
    let list = |k: &str| get(k).unwrap_or("").split(';').map(|s| s.trim().to_ascii_lowercase()).filter(|s| !s.is_empty()).collect::<Vec<_>>();
    let mut extensions = [list("X-SigerOS-Extensions"), list("X-AzzrOS-Extensions")].concat();
    for m in list("MimeType") { extensions.extend(MIME.iter().filter(|x| x.0 == m).map(|x| x.1.to_string())) }
    Some(Program { id: id.into(), names, exec, icon: get("Icon").unwrap_or(id).into(), size, single_window: on("SingleMainWindow"), extensions, hidden: on("NoDisplay") })
}

/// Look again if programs were added or removed. True when something may be different.
pub fn scan() -> bool {
    let d = dir();
    let stamp = fs::metadata(&d).and_then(|m| m.modified()).ok();
    if LIST.with_borrow(|l| l.stamp == stamp) { return false }
    let mut found: Vec<Program> = fs::read_dir(&d).into_iter().flatten().flatten().filter_map(|e| {
        let p = e.path();
        if p.extension()? != "desktop" { return None }
        parse(&p.file_stem()?.to_string_lossy(), &fs::read_to_string(&p).ok()?)
    }).collect();
    found.sort_by(|a, b| a.id.cmp(&b.id));
    LIST.with_borrow_mut(|l| {
        l.stamp = stamp;
        for p in &mut l.all { p.1 = false }
        for p in found {
            let p: &'static Program = Box::leak(Box::new(p));
            match l.all.iter_mut().find(|o| o.0.id == p.id) { Some(o) => *o = (p, true), None => l.all.push((p, true)) }
        }
    });
    crate::icons::forget();
    true
}

pub fn get(i: u16) -> Option<&'static Program> { LIST.with_borrow(|l| l.all.get(i as usize).map(|p| p.0)) }
pub fn name(i: u16) -> &'static str { get(i).map_or("?", |p| p.names[lang::lang()]) }
pub fn with_id(id: &str) -> Option<AppKind> { LIST.with_borrow(|l| l.all.iter().position(|p| p.1 && p.0.id == id)).map(|i| AppKind::Ext(i as u16)) }
/// The program that a `.desktop` file in the usual place stands for.
pub fn started_by(p: &Path) -> Option<AppKind> {
    if p.parent() != Some(dir().as_path()) || p.extension()? != "desktop" { return None }
    scan();
    with_id(p.file_stem()?.to_str()?)
}
/// The programs to show, in a fixed order.
pub fn shown() -> Vec<AppKind> { LIST.with_borrow(|l| l.all.iter().enumerate().filter(|(_, p)| p.1 && !p.0.hidden).map(|(i, _)| AppKind::Ext(i as u16)).collect()) }

/// The program that opens a file or folder.
pub fn opener(p: &Path) -> AppKind {
    if p.is_dir() { return AppKind::Files }
    let ext = p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    if ext == "deb" { return AppKind::Packages }
    LIST.with_borrow(|l| l.all.iter().position(|p| p.1 && p.0.extensions.contains(&ext))).map_or(AppKind::Editor, |i| AppKind::Ext(i as u16))
}

impl Program {
    /// The command with the file filled in where the program wants it.
    pub fn command(&self, file: Option<&Path>) -> Vec<String> {
        let file = file.map(|f| f.to_string_lossy().into_owned());
        let mut v = vec![];
        for w in &self.exec {
            match w.as_str() {
                "%f" | "%F" => v.extend(file.clone()),
                "%u" | "%U" => v.extend(file.as_ref().map(|f| format!("file://{f}"))),
                "%i" | "%c" | "%k" => {}
                w => v.push(w.replace("%%", "%")),
            }
        }
        // Kept within the root when that is not the real one.
        if let Some(p) = v[0].strip_prefix('/') { v[0] = root().join(p).to_string_lossy().into_owned() }
        v
    }
    pub fn picture(&self) -> Option<Canvas> {
        let find = || -> Option<Vec<u8>> {
            if self.icon.starts_with('/') { return fs::read(root().join(&self.icon[1..])).ok() }
            ["256x256", "128x128", "512x512", "64x64", "48x48"].iter().find_map(|s| fs::read(root().join(format!("usr/share/icons/hicolor/{s}/apps/{}.png", self.icon))).ok())
                .or_else(|| fs::read(root().join(format!("usr/share/pixmaps/{}.png", self.icon))).ok())
        };
        crate::png::decode(&find()?)
    }
}

/// What to say when a program is not there any more.
pub fn missing() -> String { tr("Program ini sudah tidak terpasang.").into() }

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn desktop_files() {
        let p = parse("x", "# hello\n[Desktop Entry]\nType=Application\nName=Sheet\nName[id]=Lembar\nExec=/usr/bin/x --a \"b \\\"c\" %f\nMimeType=text/csv;image/png;\nX-AzzrOS-Extensions=ABC;\nX-AzzrOS-Size=900x600\n[Desktop Action new]\nName=No\n").unwrap();
        assert_eq!((p.names[0], p.names[1], p.names[5], p.size), ("Lembar", "Sheet", "Sheet", (900, 600)));
        assert_eq!(p.extensions, ["abc", "csv", "png"]);
        let now = parse("x", "[Desktop Entry]\nType=Application\nName=x\nExec=y\nX-SigerOS-Extensions=abc;\nX-SigerOS-Size=900x600\n").unwrap();
        assert_eq!((now.size, &now.extensions[..]), (p.size, &p.extensions[..1]), "both spellings mean the same");
        for size in ["900x2147483647", "-2147483648x600", "0x600", "900x-1", "900", "axb"] {
            assert_eq!(parse("x", &format!("[Desktop Entry]\nType=Application\nName=X\nExec=x\nX-SigerOS-Size={size}")).unwrap().size, (800, 540), "{size}");
        }
        assert_eq!(p.command(Some(Path::new("/a b.csv")))[1..], ["--a", "b \"c", "/a b.csv"]);
        assert_eq!(p.command(None).len(), 3);
        for bad in ["", "[Desktop Entry]\nName=x\nExec=y", "[Desktop Entry]\nType=Link\nName=x\nExec=y", "[Desktop Entry]\nType=Application\nName=x\nExec= ", "[Desktop Entry]\nType=Application\nName=x\nExec=y\nHidden=true"] { assert!(parse("x", bad).is_none(), "{bad}") }
    }
}
