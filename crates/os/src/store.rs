// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! The App Store's side of the system. The store's server offers a package repository in the format of Debian, signed
//! with a key of its own. Programs are installed only when that signed list names exactly their contents, whether they
//! are downloaded here or come as a file (see `dpkg`). The program with the window is a package like any other.
use crate::{dpkg, http, record};
use deb::{version, Control, Problem, System};
use kpkg::sha2::{Digest, Sha256};
use kpkg::{hex, pgp, repo};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

/// Not the key for system updates: this one is used by a server that approves programs by itself.
const KEY: &str = include_str!("../../../store/key.asc");
const SOURCE: &str = include_str!("../../../store/source");
/// The list for everybody to read, new at every start. Only root can write there, so it needs no second check.
const LIST: &str = "var/lib/azzros-store/Packages";
/// The address somebody chose instead of the usual one; everybody may read it, because the App Store sends packages there.
const CHOSEN: &str = "var/lib/azzros-store/source";
/// What outlasts a restart; only root can look in here.
const KEPT: &str = "data/store";
/// Packages that came with the system.
const BUILT_IN: &str = "usr/share/sigeros/packages";

pub struct Entry { pub control: Control, path: String, size: u64, sha256: String }

fn entries(text: &str) -> Vec<Entry> {
    text.split("\n\n").filter_map(|s| {
        let c = Control::parse(s);
        let (path, size, sha256) = (c.get("Filename").to_string(), c.get("Size").parse().ok()?, c.get("SHA256").to_string());
        let fine = !c.name().is_empty() && !c.version().is_empty() && sha256.len() == 64 && path.starts_with("pool/") && !path.contains(char::is_whitespace);
        fine.then_some(Entry { control: c, path, size, sha256 })
    }).collect()
}

/// The newest version of a program that runs on this processor.
fn newest<'a>(all: &'a [Entry], name: &str) -> Option<&'a Entry> {
    all.iter().filter(|e| e.control.name() == name && ["all", deb::architecture()].contains(&e.control.get("Architecture"))).max_by(|a, b| version::compare(a.control.version(), b.control.version()))
}

fn text<T>(r: io::Result<T>, p: &Path) -> Result<T, String> { r.map_err(|e| format!("{}: {e}", p.display())) }
fn put(p: &Path, d: &[u8]) -> Result<(), String> {
    let go = || { if let Some(d) = p.parent() { fs::create_dir_all(d)? } let tmp = p.with_extension("new~"); let mut f = File::create(&tmp)?; f.write_all(d)?; f.sync_all()?; fs::rename(&tmp, p) };
    text(go(), p)
}

/// The store as seen by a system whose files are under `root`.
pub struct Store { sys: System, key: String, server: String }

impl Store {
    pub fn system() -> Store {
        let own = fs::read_to_string(dpkg::root().join(CHOSEN)).unwrap_or_default();
        let server = if own.trim().is_empty() { SOURCE } else { &own }.trim().trim_end_matches('/').to_string();
        #[allow(unused_mut)] let mut key = KEY.to_string();
        // Tests bring a store of their own. On SigerOS nothing can replace the key.
        #[cfg(not(target_os = "linux"))] if let Ok(k) = fs::read_to_string(dpkg::root().join("etc/store-key.asc")) { key = k }
        Store { sys: dpkg::system(), key, server }
    }
    fn at(&self, p: &str) -> PathBuf { self.sys.root.join(p) }
    pub fn list(&self) -> Vec<Entry> { entries(&fs::read_to_string(self.at(LIST)).unwrap_or_default()) }

    fn small(&self, path: &str, max: u64) -> Result<Vec<u8>, String> {
        let mut d = vec![];
        http::get(&format!("{}/{path}", self.server))?.body.take(max + 1).read_to_end(&mut d).map_err(|e| e.to_string())?;
        if d.len() as u64 > max { Err("the server sent more than it should".into()) } else { Ok(d) }
    }

    /// Get the current list. The old one stays unless the new one is genuine and not older.
    pub fn refresh(&self) -> Result<Vec<Entry>, String> {
        // A program may be approved between the two downloads; they then belong to different lists, once.
        let r = self.fetch_list().or_else(|_| self.fetch_list())?;
        Ok(entries(&r))
    }
    fn fetch_list(&self) -> Result<String, String> {
        let signed = String::from_utf8(self.small(&format!("{}/InRelease", repo::STORE_SUITE), 1 << 20)?).map_err(|_| "the list of programs is damaged")?;
        let (size, sum) = repo::index_of(&signed, &self.key)?;
        let serial = |t: &str| t.lines().find_map(|l| l.strip_prefix("SigerOS-Serial: ").or_else(|| l.strip_prefix("AzzrOS-Serial: "))?.trim().parse::<u64>().ok()).unwrap_or(0);
        let new = serial(&pgp::verified(&signed, &self.key)?);
        // Someone in between could send an old list, to bring back a program that was withdrawn.
        let last = self.at(KEPT).join("serial");
        if new < fs::read_to_string(&last).ok().and_then(|s| s.trim().parse().ok()).unwrap_or(0) { return Err("the server sent an older list than the one that is here".into()) }
        let gz = self.small(&format!("{}/{}", repo::STORE_SUITE, repo::INDEX), size.min(64 << 20))?;
        repo::check(&gz, &sum)?;
        let list = repo::unzip(&gz)?;
        put(&self.at(LIST), list.as_bytes())?;
        put(&self.at(KEPT).join("Packages"), list.as_bytes())?;
        put(&last, format!("{new}\n").as_bytes())?;
        Ok(list)
    }

    /// At start: bring the list back, and install what came with the system unless something newer is there.
    pub fn restore(&self) -> Vec<(String, String)> {
        let mut wrong = vec![];
        // Left over when the power went out.
        for p in fs::read_dir(self.at(KEPT)).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "part")) { let _ = fs::remove_file(p); }
        for (kept, to) in [("Packages", LIST), ("source", CHOSEN)] { if let Ok(d) = fs::read(self.at(KEPT).join(kept)) { if let Err(e) = put(&self.at(to), &d) { wrong.push((kept.into(), e)) } } }
        for p in fs::read_dir(self.at(BUILT_IN)).into_iter().flatten().flatten().map(|e| e.path()) {
            let one = || -> Result<(), Problem> {
                let (c, _) = deb::info(&p)?;
                if self.sys.find(c.name()).is_some_and(|o| version::compare(o.version(), c.version()).is_ge()) { return Ok(()) }
                self.sys.install(&p, false).map(|_| ())
            };
            if let Err(e) = one() { wrong.push((p.display().to_string(), e.to_string())) }
        }
        wrong
    }

    /// A copy of a package that nobody but root can change, made only if the store has approved these very contents.
    pub fn admit(&self, mut f: impl Read) -> Result<PathBuf, String> {
        let to = self.at(KEPT).join(format!("{}.part", std::process::id()));
        let sum = self.copy(&mut f, &to, &mut |_| {})?;
        let known = |all: &[Entry]| all.iter().any(|e| e.sha256 == sum);
        if known(&self.list()) { return Ok(to) }
        // It may have been approved since the list was fetched.
        let r = self.refresh();
        if r.as_ref().is_ok_and(|all| known(all)) { return Ok(to) }
        let _ = fs::remove_file(&to);
        Err(match r { Ok(_) => deb::UNAPPROVED.into(), Err(e) => format!("the App Store could not be asked about it: {e}") })
    }

    /// Copy, and say what the SHA-256 of it is.
    fn copy(&self, r: &mut impl Read, to: &Path, seen: &mut dyn FnMut(u64)) -> Result<String, String> {
        if let Some(d) = to.parent() { text(fs::create_dir_all(d), d)? }
        let (mut f, mut h, mut b, mut n) = (text(File::create(to), to)?, Sha256::new(), vec![0; 1 << 16], 0u64);
        loop {
            let k = match r.read(&mut b) { Ok(k) => k, Err(e) if e.kind() == io::ErrorKind::Interrupted => continue, Err(e) => { let _ = fs::remove_file(to); return Err(e.to_string()) } };
            if k == 0 { return Ok(hex(&h.finalize())) }
            h.update(&b[..k]);
            if let Err(e) = f.write_all(&b[..k]) { let _ = fs::remove_file(to); return Err(format!("{}: {e}", to.display())) }
            n += k as u64;
            seen(n);
        }
    }

    /// Install a program or bring it up to date, after whatever it depends on. `chain` is what is waiting for it.
    pub fn install(&self, all: &[Entry], name: &str, chain: &mut Vec<String>, say: &dyn Fn(&str, &str, u64)) -> Result<Control, String> {
        let e = newest(all, name).ok_or_else(|| format!("{name} is not in the App Store"))?;
        chain.push(name.into());
        loop {
            let Err(p) = self.sys.check(&e.control) else { break };
            let Problem::Needs(d) = &p else { return Err(p.to_string()) };
            let first = |alt: &str| alt.split(['(', ':', '[', '<']).next().unwrap_or("").trim().to_string();
            let next = d.split('|').map(first).find(|n| newest(all, n).is_some() && !chain.contains(n)).ok_or_else(|| p.to_string())?;
            self.install(all, &next, chain, say)?;
        }
        let to = self.at(KEPT).join(format!("{}.part", std::process::id()));
        let r = http::get(&format!("{}/{}", self.server, e.path))?;
        let sum = self.copy(&mut r.body.take(e.size + 1), &to, &mut |n| say("download", name, n * 100 / e.size.max(1)))?;
        if sum != e.sha256 { let _ = fs::remove_file(&to); return Err("contents do not match the signed list".into()) }
        say("install", name, 0);
        let old = self.sys.find(name);
        let r = self.sys.install(&to, false).map_err(|e| e.to_string());
        let _ = fs::remove_file(&to);
        if let Ok(c) = &r { record::change(&match old { Some(o) => format!("program {name} {} replaced by {}", o.version(), c.version()), None => format!("program {name} {} installed", c.version()) }) }
        r
    }
}

const USAGE: &str = "usage: store                      list the programs in the App Store
       store refresh              get the current list
       store install PROGRAM...   install, with whatever is needed for it
       store update [PROGRAM...]  bring installed programs up to date
       store source [ADDRESS]     show or change the server; \"default\" goes back to the usual one
To remove a program: dpkg -r PROGRAM";

/// Commands that need root's rights.
pub fn changes(a: &[String]) -> bool { a.iter().any(|x| matches!(x.as_str(), "refresh" | "install" | "update")) || (a.first().is_some_and(|x| x == "source") && a.len() > 1) }

pub fn main(a: &[String]) -> Result<i32, String> {
    // -m is for programs: one fact per line.
    let m = a.iter().any(|x| x == "-m");
    let w: Vec<&str> = a.iter().map(String::as_str).filter(|x| *x != "-m").collect();
    let _lock = changes(a).then(dpkg::lock);
    let s = Store::system();
    let shown = std::cell::Cell::new((0, 101));
    let say = |stage: &str, name: &str, pct: u64| {
        let now = (stage.len(), pct.min(100));
        if shown.replace(now) == now { return }
        if m { println!("stage {stage} {} {name}", now.1) } else if stage == "download" { print!("\r{name}: {}%   ", now.1) }
        let _ = io::stdout().flush();
    };
    let done = |c: &Control| if m { println!("done {} {}", c.name(), c.version()) } else { println!("\r{} {} installed", c.name(), c.version()) };
    let note = || if !m && std::env::var_os("AMR_VOLATILE").is_some() { println!("note: there is no data partition, so it is gone after a restart") };
    match w.first().copied() {
        None | Some("list") => {
            let all = s.list();
            let mut names: Vec<&str> = all.iter().map(|e| e.control.name()).collect();
            names.sort_unstable();
            names.dedup();
            if names.is_empty() { println!("nothing is known about the App Store yet; try: store refresh") }
            for e in names.iter().filter_map(|n| newest(&all, n)) {
                let have = match s.sys.find(e.control.name()) { None => "", Some(o) if version::compare(o.version(), e.control.version()).is_ge() => "installed", Some(_) => "update" };
                println!("{:16}  {:10}  {have:9}  {}", e.control.name(), e.control.version(), e.control.summary());
            }
        }
        Some("refresh") => { let n = s.refresh()?.len(); if !m { println!("{n} packages in the App Store") } }
        Some("install") if w.len() > 1 => {
            let all = s.refresh()?;
            for n in &w[1..] {
                let up = newest(&all, n).zip(s.sys.find(n)).is_some_and(|(e, o)| version::compare(o.version(), e.control.version()).is_ge());
                if up && !m { println!("{n} is already up to date"); continue }
                done(&s.install(&all, n, &mut vec![], &say)?);
            }
            note();
        }
        Some("update") => {
            let (all, mut n) = (s.refresh()?, 0);
            for o in s.sys.installed() {
                if w.len() > 1 && !w[1..].contains(&o.name()) { continue }
                if newest(&all, o.name()).is_some_and(|e| version::compare(e.control.version(), o.version()).is_gt()) { done(&s.install(&all, o.name(), &mut vec![], &say)?); n += 1 }
            }
            if n == 0 && !m { println!("everything is up to date") }
        }
        Some("source") => match w.get(1).copied() {
            None => println!("{}", s.server),
            Some(to) => {
                let both = [s.at(KEPT).join("source"), s.at(CHOSEN)];
                if to == "default" { for p in both { let _ = fs::remove_file(p); } record::change("App Store server: the usual one"); return Ok(0) }
                if !to.starts_with("http://") || to.contains(char::is_whitespace) { return Err("the address has to start with http:// (contents are checked by signature)".into()) }
                for p in both { put(&p, format!("{to}\n").as_bytes())? }
                record::change(&format!("App Store server: {to}"));
            }
        },
        _ => return Err(USAGE.into()),
    }
    Ok(0)
}
