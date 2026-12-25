// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! Installs Debian packages. The system's own files live in memory and are new at every start, so an
//! installed package is kept whole in `/data/packages` and unpacked again each time (see `restore`).
//! Files of [`LARGE`] bytes and more stay on the disk, in `/data/packages/<name>.d`, with a link to them where
//! the package has them; the kept package then has those links in it instead of the files.
//! What is installed is recorded where Debian does it: `/var/lib/dpkg/status` and `/var/lib/dpkg/info/*.list`.
pub mod archive;
pub mod version;

use archive::{bad, walk, Entry, Kind};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::{Path, PathBuf};

/// Files from this size on are not copied into memory.
pub const LARGE: u64 = 4 << 20;

/// Nothing outside of these is ever written to.
const PLACES: [&str; 8] = ["usr", "opt", "etc", "var", "srv", "bin", "sbin", "lib"];
/// What the system itself offers to packages that depend on it.
pub const SYSTEM: &str = "sigeros";
/// Its name before that. Programs made then ask for it.
pub const FORMER: &str = "azzros";
/// What `dpkg` answers when a package did not come through the App Store. The desktop looks for this text.
pub const UNAPPROVED: &str = "it was not submitted to the App Store";

/// The control file of a package: its fields in order.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Control(Vec<(String, String)>);

impl Control {
    pub fn parse(text: &str) -> Self {
        let mut v: Vec<(String, String)> = vec![];
        for l in text.lines() {
            if l.starts_with([' ', '\t']) { if let Some(e) = v.last_mut() { e.1 += "\n"; e.1 += l } }
            else if let Some((k, x)) = l.split_once(':') { v.push((k.trim().into(), x.trim().into())) }
        }
        Control(v)
    }
    pub fn get(&self, k: &str) -> &str { self.0.iter().find(|e| e.0.eq_ignore_ascii_case(k)).map_or("", |e| &e.1) }
    pub fn name(&self) -> &str { self.get("Package") }
    pub fn version(&self) -> &str { self.get("Version") }
    /// The first line of the description.
    pub fn summary(&self) -> &str { self.get("Description").lines().next().unwrap_or("") }
    /// Size in bytes once installed, as the package says.
    pub fn size(&self) -> u64 { self.get("Installed-Size").trim().parse::<u64>().unwrap_or(0).saturating_mul(1024) }
    pub fn text(&self) -> String { self.0.iter().map(|(k, v)| format!("{k}: {v}\n")).collect() }
}

fn valid_name(n: &str) -> bool { n.len() >= 2 && n.starts_with(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit()) && n.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "+-.".contains(c)) }

/// The control file of a package, and whether it brings scripts to run when it is installed.
pub fn info(deb: &Path) -> io::Result<(Control, bool)> {
    let (mut c, mut scripts) = (None, false);
    walk(deb, "control", &mut |e, r| {
        if e.path == "control" && e.size < 1 << 20 { let mut s = vec![]; r.read_to_end(&mut s)?; c = Some(Control::parse(&String::from_utf8_lossy(&s))) }
        scripts |= matches!(e.path.as_str(), "preinst" | "postinst");
        Ok(())
    })?;
    let c = c.ok_or_else(|| bad("the package does not say what it is"))?;
    if !valid_name(c.name()) || c.version().is_empty() { return Err(bad("the package does not say what it is")) }
    Ok((c, scripts))
}

pub fn architecture() -> &'static str { match std::env::consts::ARCH { "aarch64" => "arm64", "x86_64" => "amd64", a => a } }

/// Why a package was not installed or removed.
#[derive(Debug)]
pub enum Problem {
    Io(io::Error),
    /// Made for another kind of processor.
    Architecture(String),
    /// Needs something that is not there.
    Needs(String),
    /// Would replace a file that belongs to the system, or to the package named.
    Taken { path: String, owner: Option<String> },
    /// Another package needs the one to be removed.
    NeededBy(String),
    NotInstalled(String),
}
impl From<io::Error> for Problem { fn from(e: io::Error) -> Self { Problem::Io(e) } }
impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Problem::Io(e) => write!(f, "{e}"),
            Problem::Architecture(a) => write!(f, "the package is made for {a} processors, and this one is {}", architecture()),
            Problem::Needs(d) => write!(f, "it depends on {d}, which is not installed"),
            Problem::Taken { path, owner: Some(p) } => write!(f, "/{path} belongs to the package {p}"),
            Problem::Taken { path, owner: None } => write!(f, "/{path} belongs to the system"),
            Problem::NeededBy(p) => write!(f, "{p} depends on it"),
            Problem::NotInstalled(p) => write!(f, "{p} is not installed"),
        }
    }
}

impl Problem {
    /// Recognise what `dpkg` said about one package.
    pub fn parse(s: &str) -> Problem {
        let s = s.trim();
        let between = |a: &str, b: &str| s.strip_prefix(a)?.split_once(b).map(|x| x.0.to_string());
        if let Some(a) = between("the package is made for ", " processors, and this one is ") { return Problem::Architecture(a) }
        if let Some(d) = s.strip_prefix("it depends on ").and_then(|d| d.strip_suffix(", which is not installed")) { return Problem::Needs(d.into()) }
        if let Some((path, p)) = s.strip_prefix('/').and_then(|r| r.rsplit_once(" belongs to the package ")) { return Problem::Taken { path: path.into(), owner: Some(p.into()) } }
        if let Some(path) = s.strip_prefix('/').and_then(|r| r.strip_suffix(" belongs to the system")) { return Problem::Taken { path: path.into(), owner: None } }
        if let Some(p) = s.strip_suffix(" depends on it").filter(|p| valid_name(p)) { return Problem::NeededBy(p.into()) }
        if let Some(p) = s.strip_suffix(" is not installed").filter(|p| valid_name(p)) { return Problem::NotInstalled(p.into()) }
        Problem::Io(io::Error::other(s.to_string()))
    }
}

/// The packages of a system whose files are under `root`.
pub struct System {
    pub root: PathBuf, pub version: String,
    /// Where programs find the kept packages, if that is not where they are kept.
    pub shown: Option<PathBuf>,
}

impl System {
    pub fn new(root: impl Into<PathBuf>, version: &str) -> Self { System { root: root.into(), version: version.into(), shown: None } }
    pub fn store(&self) -> PathBuf { self.root.join("data/packages") }
    fn status(&self) -> PathBuf { self.root.join("var/lib/dpkg/status") }
    fn list_file(&self, name: &str) -> PathBuf { self.root.join(format!("var/lib/dpkg/info/{name}.list")) }

    pub fn installed(&self) -> Vec<Control> {
        fs::read_to_string(self.status()).unwrap_or_default().split("\n\n").map(Control::parse).filter(|c| valid_name(c.name())).collect()
    }
    pub fn find(&self, name: &str) -> Option<Control> { self.installed().into_iter().find(|c| c.name() == name) }
    /// The paths of a package, folders included, without a slash in front.
    pub fn files(&self, name: &str) -> Vec<String> {
        fs::read_to_string(self.list_file(name)).unwrap_or_default().lines().map(|l| l.trim_start_matches('/').to_string()).filter(|l| !l.is_empty() && l != ".").collect()
    }
    fn save(&self, all: &[Control]) -> io::Result<()> {
        let mut text = String::new();
        for c in all { let mut c = c.clone(); c.0.retain(|e| e.0 != "Status"); c.0.insert(1.min(c.0.len()), ("Status".into(), "install ok installed".into())); text += &c.text(); text.push('\n') }
        put(&self.status(), text.as_bytes())
    }
    /// What packages can depend on, once the one named is not there.
    fn have(&self, without: &str) -> Vec<(String, String)> {
        let mut v: Vec<_> = [SYSTEM, FORMER].map(|n| (n.to_string(), self.version.clone())).into();
        for c in self.installed().into_iter().filter(|c| c.name() != without) {
            for p in c.get("Provides").split(',') {
                let (n, ver) = p.split_once('(').unwrap_or((p, ""));
                if !n.trim().is_empty() { v.push((n.trim().into(), ver.trim_matches(|c: char| " =)".contains(c)).into())) }
            }
            v.push((c.name().into(), c.version().into()));
        }
        v
    }
    /// Which package owns each path.
    fn owners(&self) -> BTreeMap<String, String> { self.installed().iter().flat_map(|c| self.files(c.name()).into_iter().map(|f| (f, c.name().to_string()))).collect() }

    /// Can the package be installed as things are?
    pub fn check(&self, c: &Control) -> Result<(), Problem> {
        let a = c.get("Architecture");
        if a != "all" && a != architecture() { return Err(Problem::Architecture(a.into())) }
        let have = self.have(c.name());
        for f in ["Pre-Depends", "Depends"] { if let Some(d) = version::unmet(c.get(f), &have) { return Err(Problem::Needs(d.into())) } }
        Ok(())
    }

    /// Install a package, or replace the installed version of it, and keep it for the next start.
    pub fn install(&self, deb: &Path, force: bool) -> Result<Control, Problem> {
        let (c, _) = info(deb)?;
        if !force { self.check(&c)? }
        let mut plan = self.plan(deb, &c)?;
        // Kept first: a full disk is then noticed while nothing has changed yet.
        fs::create_dir_all(self.store())?;
        let (kept, new) = (self.store().join(format!("{}.deb", c.name())), self.store().join(format!("{}.new", c.name())));
        if !same(deb, &kept) {
            let copied = if plan.iter().any(|e| e.kind == Kind::File && e.size >= LARGE) { self.split(deb, &c, &new) } else { copy(&mut File::open(deb)?, &new).map(|_| ()) };
            if let Err(e) = copied { let _ = fs::remove_file(&new); self.sweep(c.name()); return Err(e.into()) }
        }
        let from = if new.exists() { new.as_path() } else { deb };
        if from == new { plan = self.plan(from, &c)? }
        if let Err(e) = self.unpack(from, &c, &plan) { let _ = fs::remove_file(&new); self.sweep(c.name()); return Err(e) }
        if new.exists() { fs::rename(&new, &kept)? }
        self.sweep(c.name());
        Ok(c)
    }

    fn large(&self, name: &str) -> PathBuf { self.store().join(format!("{name}.d")) }
    /// What a link to one of the large files says.
    fn link(&self, name: &str, file: &Path) -> String {
        let at = self.shown.clone().unwrap_or_else(|| self.store()).join(format!("{name}.d"));
        at.join(file.file_name().unwrap_or_default()).to_string_lossy().into_owned()
    }

    /// Write the package again with its large files next to it, and links to them inside.
    fn split(&self, deb: &Path, c: &Control, to: &Path) -> io::Result<()> {
        let dir = self.large(c.name());
        fs::create_dir_all(&dir)?;
        let mut f = io::BufWriter::new(File::create(to)?);
        let member = |f: &mut io::BufWriter<File>, name: &str, size: u64| write!(f, "{name:<16}{:<12}{:<6}{:<6}{:<8}{size:<10}`\n", 0, 0, 0, 100644);
        f.write_all(b"!<arch>\n")?;
        member(&mut f, "debian-binary", 4)?;
        f.write_all(b"2.0\n")?;
        for part in ["control", "data"] {
            let at = f.stream_position()?;
            member(&mut f, &format!("{part}.tar"), 0)?;
            walk(deb, part, &mut |e, r| {
                if e.path.is_empty() { return Ok(()) }
                if part == "data" && e.kind == Kind::File && e.size >= LARGE {
                    // A new name each time: the old version may still be running from the old file.
                    let file = (0..).map(|n| dir.join(n.to_string())).find(|p| !p.exists()).unwrap_or_default();
                    if copy(r, &file)? != e.size { return Err(io::ErrorKind::UnexpectedEof.into()) }
                    return archive::write_entry(&mut f, &Entry { kind: Kind::Link(self.link(c.name(), &file)), size: 0, ..e.clone() }, r);
                }
                archive::write_entry(&mut f, e, r)
            })?;
            f.write_all(&[0; 1024])?;
            let end = f.stream_position()?;
            f.seek(SeekFrom::Start(at))?;
            member(&mut f, &format!("{part}.tar"), end - at - 60)?;
            f.seek(SeekFrom::Start(end))?;
        }
        f.flush()?;
        f.get_ref().sync_all()
    }

    /// Delete large files that no kept package links to any more.
    fn sweep(&self, name: &str) {
        let dir = self.large(name);
        if !dir.exists() { return }
        let mut used = BTreeSet::new();
        let kept = self.store().join(format!("{name}.deb"));
        if kept.exists() && walk(&kept, "data", &mut |e, _| { if let Kind::Link(t) = &e.kind { used.extend(Path::new(t).file_name().map(|n| n.to_owned())); } Ok(()) }).is_err() { return }
        for e in fs::read_dir(&dir).into_iter().flatten().flatten() { if !used.contains(&e.file_name()) { let _ = fs::remove_file(e.path()); } }
        let _ = fs::remove_dir(dir);
    }

    /// Read the whole package once, which shows whether it is sound, and see whether it would get in something's way.
    fn plan(&self, deb: &Path, c: &Control) -> Result<Vec<Entry>, Problem> {
        let owners = self.owners();
        let (mut all, mut seen, mut taken) = (vec![], BTreeSet::new(), None);
        walk(deb, "data", &mut |e, r| {
            if e.path.is_empty() { return Ok(()) }
            let top = e.path.split('/').next().unwrap_or("");
            if !PLACES.contains(&top) || (e.path == top && e.kind != Kind::Dir) { return Err(bad(format!("the package wants to write to /{}", e.path))) }
            // Writing through a link could end up anywhere.
            for (i, _) in e.path.match_indices('/') { if all.iter().any(|o: &Entry| o.path == e.path[..i] && o.kind != Kind::Dir) { return Err(bad(format!("/{} goes through a link", e.path))) } }
            if e.kind != Kind::Dir && taken.is_none() {
                let owner = owners.get(&e.path);
                if owner.is_none_or(|o| o != c.name()) && (owner.is_some() || fs::symlink_metadata(self.root.join(&e.path)).is_ok()) { taken = Some(Problem::Taken { path: e.path.clone(), owner: owner.cloned() }) }
            }
            let n = io::copy(r, &mut io::sink())?;
            if n != e.size { return Err(io::ErrorKind::UnexpectedEof.into()) }
            if seen.insert(e.path.clone()) { all.push(e.clone()) }
            Ok(())
        })?;
        match taken { Some(t) => Err(t), None => Ok(all) }
    }

    fn unpack(&self, deb: &Path, c: &Control, plan: &[Entry]) -> Result<(), Problem> {
        let old = self.files(c.name());
        // Recorded before the first file is written, so that whatever happens it can be removed.
        let mut list: Vec<&str> = plan.iter().map(|e| e.path.as_str()).collect();
        list.extend(old.iter().map(|s| s.as_str()).filter(|o| !plan.iter().any(|e| e.path == *o)));
        put(&self.list_file(c.name()), lines(&list).as_bytes())?;
        let mut all = self.installed();
        all.retain(|o| o.name() != c.name());
        all.push(c.clone());
        all.sort_by(|a, b| a.name().cmp(b.name()));
        self.save(&all)?;
        let done = walk(deb, "data", &mut |e, r| {
            if e.path.is_empty() { return Ok(()) }
            let to = self.root.join(&e.path);
            if e.kind == Kind::Dir { return if to.is_dir() { Ok(()) } else { fs::create_dir_all(&to) } }
            if let Some(d) = to.parent() { fs::create_dir_all(d)? }
            // Next to it and then renamed: a program that is running keeps its old file.
            let mut tmp = to.clone().into_os_string();
            tmp.push(".dpkg-new");
            let tmp = PathBuf::from(tmp);
            let _ = fs::remove_file(&tmp);
            match &e.kind {
                Kind::Link(t) => symlink(t, &tmp)?,
                Kind::Hard(t) => fs::hard_link(self.root.join(t), &tmp)?,
                _ => {
                    let mut f = File::create(&tmp)?;
                    io::copy(r, &mut f)?;
                    // Programs here have no use for running as someone else.
                    f.set_permissions(fs::Permissions::from_mode(e.mode & 0o777))?;
                }
            }
            fs::rename(&tmp, &to).inspect_err(|_| { let _ = fs::remove_file(&tmp); })
        });
        if let Err(e) = done { if old.is_empty() { let _ = self.erase(c.name()); } return Err(e.into()) }
        let gone: Vec<String> = old.into_iter().filter(|o| !plan.iter().any(|e| e.path == *o)).collect();
        self.delete(&gone, c.name());
        put(&self.list_file(c.name()), lines(&plan.iter().map(|e| e.path.as_str()).collect::<Vec<_>>()).as_bytes())?;
        Ok(())
    }

    /// Delete files and then the folders that are empty after that, except what other packages have as well.
    fn delete(&self, paths: &[String], name: &str) {
        let mut others = self.owners();
        others.retain(|_, o| o != name);
        let kept: BTreeSet<String> = self.installed().iter().filter(|c| c.name() != name).flat_map(|c| self.files(c.name())).collect();
        let mut paths: Vec<&String> = paths.iter().filter(|p| !kept.contains(*p) && !others.contains_key(*p)).collect();
        paths.sort_by(|a, b| b.cmp(a));
        for p in paths {
            let f = self.root.join(p);
            let Ok(m) = fs::symlink_metadata(&f) else { continue };
            // Folders only go when nothing is left in them, and the top ones never.
            let _ = if m.is_dir() { if p.contains('/') { fs::remove_dir(&f) } else { Ok(()) } } else { fs::remove_file(&f) };
        }
    }
    fn erase(&self, name: &str) -> io::Result<()> {
        self.delete(&self.files(name), name);
        let mut all = self.installed();
        all.retain(|c| c.name() != name);
        self.save(&all)?;
        fs::remove_file(self.list_file(name))
    }

    pub fn remove(&self, name: &str, force: bool) -> Result<(), Problem> {
        if self.find(name).is_none() { return Err(Problem::NotInstalled(name.into())) }
        if !force {
            let (all, rest) = (self.have(""), self.have(name));
            for c in self.installed() {
                if c.name() != name && version::unmet(c.get("Depends"), &all).is_none() && version::unmet(c.get("Depends"), &rest).is_some() { return Err(Problem::NeededBy(c.name().into())) }
            }
        }
        match fs::remove_file(self.store().join(format!("{name}.deb"))) { Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e.into()), _ => {} }
        self.erase(name)?;
        self.sweep(name);
        Ok(())
    }

    /// At start: unpack everything that was installed before. Returns what went wrong, by file.
    pub fn restore(&self) -> Vec<(String, Problem)> {
        let mut wrong = vec![];
        let base = |p: &Path| p.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let mut debs: Vec<PathBuf> = fs::read_dir(self.store()).into_iter().flatten().flatten().map(|e| e.path()).collect();
        debs.sort();
        for p in debs {
            if p.is_dir() { continue }
            match p.extension().and_then(|e| e.to_str()) {
                // Left over when the power went out during an installation.
                Some("new") => { let _ = fs::remove_file(&p); }
                Some("deb") => {
                    let one = || -> Result<(), Problem> { let (c, _) = info(&p)?; let plan = self.plan(&p, &c)?; self.unpack(&p, &c, &plan) };
                    if let Err(e) = one() { wrong.push((base(&p), e)) }
                    if let Some(n) = p.file_stem().and_then(|n| n.to_str()) { self.sweep(n) }
                }
                _ => {}
            }
        }
        // Put here from outside, while the computer was off: these are installed now, as if by hand.
        for p in fs::read_dir(self.store().join("new")).into_iter().flatten().flatten().map(|e| e.path()) {
            if let Err(e) = self.install(&p, false) { wrong.push((base(&p), e)) }
            let _ = fs::remove_file(p);
        }
        wrong
    }
}

fn lines(paths: &[&str]) -> String { paths.iter().fold(String::from("/.\n"), |s, p| s + "/" + p + "\n") }
fn put(p: &Path, d: &[u8]) -> io::Result<()> {
    if let Some(d) = p.parent() { fs::create_dir_all(d)? }
    let tmp = p.with_extension("tmp~");
    let mut f = File::create(&tmp)?;
    f.write_all(d)?;
    fs::rename(tmp, p)
}
/// Copy to a new file and make sure that it is on the disk.
fn copy(r: &mut dyn Read, to: &Path) -> io::Result<u64> { let mut f = File::create(to)?; let n = io::copy(r, &mut f)?; f.sync_all()?; Ok(n) }
fn same(a: &Path, b: &Path) -> bool { matches!((fs::canonicalize(a), fs::canonicalize(b)), (Ok(a), Ok(b)) if a == b) }
