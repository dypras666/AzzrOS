// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! `update`: newer versions of the system and of the kernel, and the way back.
//!
//! Nothing that works is ever overwritten. The image's own files stay as they are; an update is put next to them on
//! the data partition, and one small file, written last, says what to start. The boot program marks a new version
//! "try" before starting it, and `confirm` below marks it "good" once the desktop has stayed up. If that does not
//! happen, for whatever reason, the next start uses the previous version again.
//!
//! What was asked for is written to a job file first and removed last, so work that was cut short can be resumed.
#[cfg(target_os = "linux")] use crate::session::may_administer;
use crate::{fetch, http, kernel, record};
use bootstate::{plain, Kernel, Mark, Slot, Sum, System};
use desktop::app::{civil, human, now_secs, write_atomic};
use kpkg::drivers::{norm, Cpio};
use kpkg::repo::{self, numbers, Package, Release};
use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// The version of this program. Set from outside only to make packages for tests.
const VERSION: &str = match option_env!("SIGEROS_VERSION") { Some(v) => v, None => env!("CARGO_PKG_VERSION") };
const DIR: &str = "/data/boot";
/// Where a running update reports; gone after a restart, which is what tells an old report from a new one.
const RUN: &str = "/run/update";
const USAGE: &str = "usage: update [status | check [system] [kernel] [--edge] | install [system] [kernel] [--edge] | resume | pause | cancel | rollback | reset | history | source [ADDRESS|-]]";

fn text(p: impl AsRef<Path>) -> String { fs::read_to_string(p).unwrap_or_default().trim().to_string() }
fn at<T>(p: &Path, r: io::Result<T>) -> Result<T, String> { r.map_err(|e| format!("{}: {e}", p.display())) }

/// What is running now.
struct Now { release: String, factory: String, name: String, version: String, build: u64, image: u64, boot: String }
impl Now {
    fn read() -> Now {
        let os = text("/etc/os-release");
        let os = |k: &str| os.lines().find_map(|l| l.strip_prefix(k)?.strip_prefix('=')).map(|v| v.trim_matches('"').to_string());
        let cmd = text("/proc/cmdline");
        // The boot program adds these at the end.
        let cmd = |k: &str| cmd.split_whitespace().rev().find_map(|w| w.strip_prefix(k)).map(String::from);
        let build = text("/etc/build-time").parse().unwrap_or(0);
        Now { release: text("/proc/sys/kernel/osrelease"), factory: text("/etc/kernel-release"), name: os("NAME").unwrap_or_else(|| "SigerOS".into()), version: os("VERSION_ID").unwrap_or_else(|| VERSION.into()),
            build, image: cmd("amr.image=").and_then(|v| v.parse().ok()).unwrap_or(build), boot: cmd("amr.boot=").unwrap_or_else(|| "builtin".into()) }
    }
}

fn slots(dir: &Path) -> [Option<Slot>; 2] { Slot::both(&fs::read(dir.join("state")).unwrap_or_default()) }
fn save(dir: &Path, s: &[Option<Slot>; 2]) -> Result<(), String> {
    let l = |i: usize| Slot::line(s[i].as_ref()).ok_or("the version names are too long");
    let f = dir.join("state");
    at(&f, write_atomic(&f, (l(0)? + l(1)?.as_str()).as_bytes()))?;
    unsafe { libc::sync() };
    if slots(dir) == *s { Ok(()) } else { Err(format!("{}: not written correctly", f.display())) }
}

/// What a slot stands for, for people: "0.2.1, kernel 7.3.10-edge-arm64".
fn describe(s: &Slot) -> String {
    let v: Vec<String> = s.system.iter().map(|y| format!("system {}", y.version)).chain(s.kernel.iter().map(|k| format!("kernel {}", k.release))).collect();
    if v.is_empty() { "built-in version".into() } else { v.join(", ") }
}

const EMPTY: Slot = Slot { mark: Mark::Good, kernel: None, system: None };

/// What a new version adds to, and what to go back to should it fail.
fn foundation(s: &[Option<Slot>; 2], now: &Now) -> Result<(Slot, Option<Slot>), String> {
    let known = |s: &Option<Slot>| s.clone().filter(|s| s.mark == Mark::Good);
    let (mut a, b) = match &s[0] {
        Some(a) if a.mark == Mark::Try => return Err("the new version is still being tried out; wait until it has proved itself".into()),
        Some(a) if a.mark == Mark::New => (a.clone(), known(&s[1])),
        // Started by hand from the boot menu, which says that the installed one is no good.
        Some(a) if a.mark == Mark::Good && now.boot == "builtin" && now.image > 0 => (EMPTY, None),
        Some(a) if a.mark == Mark::Good && now.boot != "previous" => (a.clone(), Some(a.clone())),
        _ => (known(&s[1]).unwrap_or(EMPTY), known(&s[1])),
    };
    // A newer image has overtaken this one, and the boot program skips it.
    if a.system.as_ref().is_some_and(|y| y.build <= now.image) { a.system = None }
    Ok((a, b))
}

/// What the next start will use, if that is something else than what is running.
fn upcoming(s: &[Option<Slot>; 2], now: &Now) -> Option<String> {
    let next = match &s[0] {
        Some(a) if matches!(a.mark, Mark::New | Mark::Good) => a.clone(),
        Some(a) if a.mark == Mark::Try && now.boot == "trial" => return None,
        _ => s[1].clone().filter(|b| b.mark == Mark::Good).unwrap_or(EMPTY),
    };
    let release = next.kernel.as_ref().map_or(&now.factory, |k| &k.release);
    let build = next.system.as_ref().map_or(now.image, |y| y.build.max(now.image));
    (*release != now.release || build != now.build || next.mark == Mark::New).then(|| describe(&next))
}

/// Called by init while a new version is on trial and the system is evidently working.
#[cfg(target_os = "linux")]
pub fn confirm() {
    let (d, now) = (Path::new(DIR), Now::read());
    let mut s = slots(d);
    let Some(a) = s[0].as_mut().filter(|a| a.mark == Mark::Try && now.boot == "trial" && a.kernel.as_ref().is_none_or(|k| k.release == now.release)) else { return };
    a.mark = Mark::Good;
    let what = describe(a);
    match save(d, &s) { Ok(()) => { note(d, &format!("works: {what}")); eprintln!("init: the new version works and will be kept") } Err(e) => eprintln!("update: {e}") }
}
#[cfg(target_os = "linux")]
pub fn on_trial() -> bool { Now::read().boot == "trial" && slots(Path::new(DIR))[0].as_ref().is_some_and(|s| s.mark == Mark::Try) }
/// Called by init when someone restarts the computer before a new version could prove itself: that is no failure, so it
/// gets another trial at the next start.
#[cfg(target_os = "linux")]
pub fn undecided() {
    let mut s = slots(Path::new(DIR));
    if let Some(a) = s[0].as_mut().filter(|a| a.mark == Mark::Try) { a.mark = Mark::New; if let Err(e) = save(Path::new(DIR), &s) { eprintln!("update: {e}") } }
}
/// False if the computer had no screen when the update was installed.
#[cfg(target_os = "linux")]
pub fn needs_screen() -> bool { text(Path::new(DIR).join("screen")) != "0" }
/// Called by init at each start: keeps a record of a version that was given up by the boot program, and leaves word for
/// the desktop about anything the user should know.
#[cfg(target_os = "linux")]
pub fn at_boot() {
    let d = Path::new(DIR);
    let tell = |t: String| { let _ = fs::create_dir_all(RUN).and_then(|_| fs::write(Path::new(RUN).join("notice"), t)); };
    if !load_job(d).is_empty() { tell("job unfinished".into()) }
    if on_trial() { if let Some(a) = &slots(d)[0] { tell(format!("trial {}", describe(a))) } }
    if let Some(a) = slots(d)[0].as_ref().filter(|a| a.mark == Mark::Bad) {
        let t = format!("failed, went back: {}", describe(a));
        if !text(d.join("history")).lines().last().is_some_and(|l| l.ends_with(&t)) { note(d, &t); tell(format!("failed {}", describe(a))) }
    }
}

/// Something that a person did. It is in the log too, where it lasts longer.
fn note_by(dir: &Path, what: &str) {
    record::change(&format!("update {what}"));
    note(dir, &format!("{what}; by {}", record::who()));
}
/// A line in the history, which keeps the last two hundred.
fn note(dir: &Path, what: &str) {
    let f = dir.join("history");
    let (y, m, d, h, mi, _) = civil(now_secs());
    let old = text(&f);
    let old: Vec<&str> = old.lines().collect();
    let t: String = old[old.len().saturating_sub(199)..].iter().map(|l| format!("{l}\n")).collect();
    if let Err(e) = write_atomic(&f, format!("{t}{y}-{m:02}-{d:02} {h:02}:{mi:02} UTC  {what}\n").as_bytes()) { eprintln!("update: {}: {e}", f.display()) }
}

/// One package to install.
#[derive(Clone, Debug, PartialEq)]
struct Item { system: bool, server: String, package: Package }
impl Item {
    fn name(&self) -> String { format!("{} {}", if self.system { "system" } else { "kernel" }, self.package.release) }
    fn file(&self, dir: &Path) -> PathBuf { dir.join("download").join(format!("{}.deb", &self.package.sha256[..16])) }
    fn servers(&self) -> Vec<String> {
        let mut v = vec![self.server.clone()];
        if !self.system { v.extend(repo::MIRRORS.iter().map(|m| m.to_string()).filter(|m| *m != self.server)) }
        v
    }
}

fn save_job(dir: &Path, job: &[Item]) -> Result<(), String> {
    let t: String = job.iter().map(|i| { let p = &i.package; format!("{} {} {} {} {} {} {}\n", if i.system { "system" } else { "kernel" }, i.server, p.release, p.package, p.path, p.size, p.sha256) }).collect();
    let f = dir.join("job");
    at(&f, write_atomic(&f, t.as_bytes()))?;
    // FAT only writes a new name to the disk seconds later, and the plug may be pulled before that.
    unsafe { libc::sync() };
    Ok(())
}
fn load_job(dir: &Path) -> Vec<Item> {
    let one = |l: &str| {
        let w: Vec<&str> = l.split(' ').collect();
        let [kind, server, release, package, path, size, sha] = w[..] else { return None };
        let ok = plain(release) && sha.len() == 64 && sha.bytes().all(|b| b.is_ascii_hexdigit()) && matches!(kind, "system" | "kernel");
        ok.then_some(Item { system: kind == "system", server: server.into(), package: Package { release: release.into(), package: package.into(), path: path.into(), size: size.parse().ok()?, sha256: sha.into() } })
    };
    // A damaged list is no list: half of what was asked for would be a different update.
    let job: Vec<Item> = text(dir.join("job")).lines().map(one).collect::<Option<_>>().unwrap_or_default();
    // Installed, but the power went before the list was removed.
    let done = |i: &Item| slots(dir)[0].as_ref().is_some_and(|s| if i.system { s.system.as_ref().is_some_and(|y| y.version == i.package.release) } else { s.kernel.as_ref().is_some_and(|k| k.release == i.package.release) });
    if job.iter().all(done) { vec![] } else { job }
}

/// The server for system updates and the key its index must be signed with.
fn source(dir: &Path) -> Option<String> { [dir.join("source"), "/etc/update-source".into()].iter().map(text).find(|s| !s.is_empty()) }
fn look_system(dir: &Path) -> Result<(String, Release), String> {
    let s = source(dir).ok_or("no update server has been set")?;
    let key = fs::read_to_string("/etc/update-key").map_err(|_| "this image was made without a key for updates")?;
    let (base, t) = kernel::index(&s, repo::SYSTEM_SUITE, &key)?;
    Ok((base, repo::newest_system(&t)?))
}

/// Progress, for a person at a terminal or, with -m, for a program.
struct Out { m: bool, last: Cell<(&'static str, u64, u64)> }
impl Out {
    fn new(m: bool) -> Out { Out { m, last: Cell::new(("", 0, 0)) } }
    fn log(&self, t: &str) { println!("{}{t}", if self.m { "log " } else if self.last.replace(("", 0, 0)).0.is_empty() { "" } else { "\r\x1b[K" }); let _ = io::stdout().flush(); }
    fn stage(&self, stage: &'static str, n: u64, size: u64) {
        let (n, size) = (n.min(size), size.max(1));
        let (pct, step) = (n * 100 / size, n >> 18);
        if self.last.get() == (stage, pct, step) { return }
        self.last.set((stage, pct, step));
        if self.m { println!("stage {stage} {pct} {n} {size}") } else { print!("\r\x1b[K{stage} {pct}%") }
        let _ = io::stdout().flush();
    }
}

fn room(dir: &Path) -> u64 {
    let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
    let Ok(c) = std::ffi::CString::new(dir.to_string_lossy().as_bytes()) else { return 0 };
    if unsafe { libc::statvfs(c.as_ptr(), &mut s) } == 0 { s.f_bavail as u64 * s.f_frsize as u64 } else { 0 }
}

/// Held as long as the file is open.
fn lock(dir: &Path) -> Result<File, String> {
    let f = dir.join("lock");
    let l = at(&f, fs::create_dir_all(dir).and_then(|_| File::create(&f)))?;
    // `busy` holds it for a moment too, so one refusal does not mean much.
    for _ in 0..10 { if take(&l) { return Ok(l) } std::thread::sleep(Duration::from_millis(50)) }
    Err("another update is running".into())
}
fn take(l: &File) -> bool { unsafe { libc::flock(l.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) == 0 } }

/// Written completely and read back, before anything refers to it.
fn put(p: &Path, d: &[u8]) -> Result<(), String> {
    at(p, write_atomic(p, d))?;
    if Sum::of(&at(p, fs::read(p))?) == Sum::of(d) { Ok(()) } else { Err(format!("{}: not written correctly; the disk may be failing", p.display())) }
}

/// Files that no version needs any more.
fn sweep(dir: &Path, s: &[Option<Slot>; 2], job: &[Item]) {
    let keep: BTreeSet<String> = s.iter().flatten().filter(|s| s.mark != Mark::Bad).flat_map(|s| s.kernel.iter().flat_map(|k| k.files()).chain(s.system.iter().map(|y| y.file()))).collect();
    let wanted: Vec<PathBuf> = job.iter().flat_map(|i| { let f = i.file(dir); [f.with_extension("part"), f] }).collect();
    let list = |d: &Path| fs::read_dir(d).into_iter().flatten().flatten().map(|f| (f.file_name().to_string_lossy().into_owned(), f.path())).collect::<Vec<_>>();
    for (n, p) in list(dir) { if (["kernel-", "drivers-", "system-"].iter().any(|k| n.starts_with(k)) && !keep.contains(&n)) || n.ends_with(".tmp~") { let _ = fs::remove_file(p); } }
    for (_, p) in list(&dir.join("download")) { if !wanted.contains(&p) { let _ = fs::remove_file(p); } }
}

/// The files of a system package as an archive that follows the image's own. The program is setuid root, as in the image.
fn overlay(files: &BTreeMap<String, Vec<u8>>, build: u64) -> Vec<u8> {
    let mut c = Cpio::new(build as u32);
    let mut dirs = BTreeSet::new();
    for p in files.keys() { for (i, _) in p.match_indices('/') { dirs.insert(&p[..i]); } }
    for d in dirs { c.add(d, 0o40755, (0, 0), b"") }
    for (p, d) in files { c.add(p, match p.as_str() { "bin/amros" => 0o104755, p if p.starts_with("bin/") => 0o100755, _ => 0o100644 }, (0, 0), d) }
    c.finish()
}

/// Takes a system package apart and refuses it unless its program runs here, with the kernel that is running now.
fn unpack_system(file: &Path, version: &str, run: &Path) -> Result<(Vec<u8>, u64), String> {
    let mut got: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    // Drivers belong to the kernel's package.
    let mut want = |p: &str| ["bin/", "etc/", "lib/", "usr/"].iter().any(|d| p.starts_with(d)) && !p.starts_with("lib/modules") && !p.split('/').any(|x| x == "..");
    at(file, deb_files(file, &mut want, &mut got))?;
    let build = got.get("etc/build-time").and_then(|b| std::str::from_utf8(b).ok()?.trim().parse().ok()).ok_or("the package does not say when it was made")?;
    let amros = got.get("bin/amros").ok_or("bin/amros is missing from the package")?;
    // A 64-bit little-endian ELF program for ARM64.
    if amros.get(..6) != Some(b"\x7fELF\x02\x01") || amros.get(18..20) != Some(&[183, 0]) { return Err("the program in this package is not for this computer".into()) }
    if cfg!(target_os = "linux") {
        let p = run.join("amros");
        at(&p, fs::create_dir_all(run).and_then(|_| fs::write(&p, amros)).and_then(|_| fs::set_permissions(&p, std::os::unix::fs::PermissionsExt::from_mode(0o755))))?;
        let r = try_out(&p, version);
        let _ = fs::remove_file(&p);
        r?;
    }
    Ok((overlay(&got, build), build))
}
fn deb_files(file: &Path, want: &mut dyn FnMut(&str) -> bool, got: &mut BTreeMap<String, Vec<u8>>) -> io::Result<()> { kpkg::deb::files(io::BufReader::new(File::open(file)?), want, &mut |p, d| { got.insert(p.to_string(), d); }) }

/// The new program draws a desktop without a screen and says its version.
fn try_out(p: &Path, version: &str) -> Result<(), String> {
    let mut c = at(p, Command::new(p).args(["update", "selftest"]).env("HOME", "/run/update").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn())?;
    let t = Instant::now();
    let status = loop {
        match c.try_wait() { Ok(Some(s)) => break s, Ok(None) if t.elapsed() < Duration::from_secs(60) => std::thread::sleep(Duration::from_millis(50)), _ => { let _ = c.kill(); let _ = c.wait(); return Err("the new version hangs in its self-test".into()) } }
    };
    let mut o = String::new();
    if let Some(mut s) = c.stdout.take() { let _ = s.read_to_string(&mut o); }
    if !status.success() { return Err(format!("the new version fails its self-test ({status})")) }
    if o.trim() == version { Ok(()) } else { Err(format!("the package says {version}, its program says {}", o.trim())) }
}
fn selftest() {
    let mut d = desktop::wm::Desktop::new(1024, 640, desktop::app::Settings::default());
    d.save_settings = false;
    for k in [desktop::app::AppKind::Files, desktop::app::AppKind::Settings, desktop::app::AppKind::About] { d.open(k, None) }
    d.tick();
    d.render();
    println!("{VERSION}");
}

/// Everything about this computer that decides what gets installed.
struct Host { board: bool, have: BTreeSet<String>, now: Now, run: PathBuf, unit: Duration }

/// Downloads, checks and installs the job. Each step can be repeated, so being cut short at any point does no harm.
fn install(dir: &Path, h: &Host, job: &[Item], out: &Out) -> Result<Slot, String> {
    let s = slots(dir);
    let (mut new, previous) = foundation(&s, &h.now)?;
    at(dir, fs::create_dir_all(dir.join("download")))?;
    save_job(dir, job)?;
    // Whatever still runs or can be gone back to stays; the rest makes room.
    sweep(dir, &s, job);
    let missing: u64 = job.iter().map(|i| i.package.size - fetch::have(&i.file(dir), i.package.size)).sum();
    let need = missing + (64 << 20);
    if room(dir) < need { return Err(format!("not enough space: {} needed, {} free", human(need), human(room(dir)))) }
    let total: u64 = job.iter().map(|i| i.package.size).sum();
    let mut before = 0;
    for (n, i) in job.iter().enumerate() {
        let told = Cell::new(false);
        fetch::fetch(&i.servers(), &i.package, &i.file(dir), h.unit, &|e| match e {
            fetch::Note::Bytes(k) => out.stage("download", before + k, total),
            fetch::Note::Source(url, 0) => { told.set(true); out.log(&format!("Get:{} {} [{}] {url}", n + 1, i.name(), human(i.package.size))) }
            fetch::Note::Source(url, from) => { out.log(&format!("{}:{} from {} {url}", if told.replace(true) { "Continue" } else { "Resume" }, n + 1, human(from))) }
            fetch::Note::Waiting(why, d) => { out.log(&format!("{why}; trying again in {} s", d.as_secs())); out.stage("wait", before + fetch::have(&i.file(dir), i.package.size), total) }
        })?;
        before += i.package.size;
        out.log(&format!("Verified {} (SHA-256 {}…)", i.name(), &i.package.sha256[..12]));
    }
    for i in job {
        let (f, release) = (i.file(dir), &i.package.release);
        out.log(&format!("Unpacking {}", i.name()));
        out.stage("unpack", 0, 100);
        if i.system {
            let (d, build) = unpack_system(&f, release, &h.run)?;
            if build <= h.now.image { return Err(format!("system {release} is older than the image this computer was set up with")) }
            out.log("Self-test of the new version passed");
            out.stage("pack", 50, 100);
            let y = System { version: release.clone(), build, sum: Sum::of(&d) };
            put(&dir.join(y.file()), &d)?;
            new.system = Some(y);
        } else {
            let (k, d) = kernel::unpack(&f, release, h.board, &h.have, &|n, size| out.stage("unpack", n, size))?;
            out.log("Kernel and drivers belong together");
            out.stage("pack", 0, 100);
            let k = kernel::pack(&k)?;
            out.stage("pack", 60, 100);
            let p: Kernel = kernel::parts(release, &k, &d);
            let [a, b] = p.files();
            put(&dir.join(a), &k)?;
            put(&dir.join(b), &d)?;
            new.kernel = Some(p);
        }
    }
    // Whether the new version has to bring up the desktop to pass, or this computer has no screen anyway.
    let screen = fs::read_dir("/sys/class/drm").into_iter().flatten().flatten().any(|c| text(c.path().join("status")) == "connected");
    put(&dir.join("screen"), if screen { b"1" } else { b"0" })?;
    unsafe { libc::sync() };
    new.mark = Mark::New;
    let s = [Some(new.clone()), previous];
    // From here on the new version is used; everything it needs is on the disk.
    save(dir, &s)?;
    note_by(dir, &format!("installed: {}", describe(&new)));
    let _ = fs::remove_file(dir.join("job"));
    sweep(dir, &s, &[]);
    unsafe { libc::sync() };
    out.stage("pack", 100, 100);
    Ok(new)
}

/// The version before the installed one, or the image's own.
fn rollback(dir: &Path) -> Result<String, String> {
    let s = slots(dir);
    if s == [None, None] { return Err("nothing has been installed; the built-in version is the only one".into()) }
    let known = |s: &Option<Slot>| s.clone().filter(|s| s.mark == Mark::Good);
    // After a failure the one before it is already in use, so go back one further.
    let to = match &s[0] { Some(a) if a.mark == Mark::Bad => None, _ => known(&s[1]) };
    let what = to.as_ref().map_or("built-in version".into(), describe);
    save(dir, &[to, None])?;
    note_by(dir, &format!("went back by hand: {what}"));
    Ok(what)
}

fn pid(run: &Path) -> Option<i32> { text(run.join("log")).lines().find_map(|l| l.strip_prefix("pid ")?.parse().ok()) }
fn busy(dir: &Path) -> bool { File::open(dir.join("lock")).is_ok_and(|l| !take(&l)) }

#[cfg(not(target_os = "linux"))] fn may_administer() -> bool { true }

struct Status { now: Now, slots: [Option<Slot>; 2], job: Vec<Item> }
fn status(dir: &Path, m: bool) -> Status {
    let st = Status { now: Now::read(), slots: slots(dir), job: load_job(dir) };
    let (n, s) = (&st.now, &st.slots);
    let done: u64 = st.job.iter().map(|i| fetch::have(&i.file(dir), i.package.size)).sum();
    let size: u64 = st.job.iter().map(|i| i.package.size).sum();
    let first = |k: Mark| s[0].as_ref().filter(|a| a.mark == k);
    // Going back is possible while something is installed that has not already been given up.
    let back = s[0].as_ref().is_some_and(|a| a.mark != Mark::Bad) || s[1].is_some();
    if m {
        println!("name {}\nversion {}\nrunning {}\nfactory {}\nboot {}\nbusy {}\nback {}\nadmin {}", n.name, n.version, n.release, n.factory, n.boot, busy(dir) as i32, back as i32, may_administer() as i32);
        println!("source {}", source(dir).unwrap_or_default());
        if let Some(p) = upcoming(s, n) { println!("pending {p}") }
        if let Some(a) = first(Mark::Bad) { println!("bad {}", describe(a)) }
        if !st.job.is_empty() { println!("job {done} {size} {}", st.job.iter().map(Item::name).collect::<Vec<_>>().join(", ")) }
    } else {
        println!("{} {}, kernel {}{}", n.name, n.version, n.release, match n.boot.as_str() { "trial" if first(Mark::Try).is_some() => " (on trial)", "previous" => " (previous version, the newer one failed)", _ => "" });
        println!("built in:       kernel {}", n.factory);
        if let Some(p) = upcoming(s, n) { println!("after restart:  {p}") }
        if let Some(a) = first(Mark::Bad) { println!("failed, unused: {}", describe(a)) }
        if let Some(b) = &s[1] { println!("to go back to:  {}", describe(b)) }
        if !st.job.is_empty() { println!("unfinished:     {} ({} of {}); continue with: update resume", st.job.iter().map(Item::name).collect::<Vec<_>>().join(", "), human(done), human(size)) }
    }
    st
}

/// Whether this very version was tried here and given up.
fn failed(s: &[Option<Slot>; 2], p: &Package, system: bool) -> bool {
    s[0].as_ref().filter(|a| a.mark == Mark::Bad).is_some_and(|a| if system { a.system.as_ref().is_some_and(|y| y.version == p.release) } else { a.kernel.as_ref().is_some_and(|k| k.release == p.release) })
}

/// Newest system and kernel, each with whether it is worth installing here. Asks both servers at the same time.
type Found<T> = Result<(String, T, bool), String>;
fn check(dir: &Path, st: &Status, system: bool, branch: Option<&str>) -> (Found<Release>, Found<Package>) {
    let skipped = || "not asked for".to_string();
    let (s, k) = std::thread::scope(|t| {
        let k = t.spawn(move || branch.map_or(Err(skipped()), kernel::look));
        (if system { look_system(dir) } else { Err(skipped()) }, k.join().unwrap_or_else(|_| Err("failed".into())))
    });
    let pending = st.slots[0].as_ref().filter(|a| a.mark == Mark::New);
    let system = s.map(|(b, r)| {
        let have = pending.is_some_and(|a| a.system.as_ref().is_some_and(|y| y.version == r.package.release));
        let newer = !have && numbers(&r.package.release) > numbers(&st.now.version) && r.build > st.now.build;
        (b, r, newer)
    });
    let k = k.map(|(b, p)| {
        let have = pending.is_some_and(|a| a.kernel.as_ref().is_some_and(|k| k.release == p.release));
        let newer = !have && (kernel::branch_of(&st.now.release) != kernel::branch_of(&p.release) || numbers(&p.release) > numbers(&st.now.release));
        (b, p, newer)
    });
    (system, k)
}

/// Installs in the background, reporting to a file, so that closing a window or losing the desktop does not stop it.
fn detach(args: &[String]) -> Result<(), String> {
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut c = Command::new(me);
    c.args(["update", "worker"]).args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    // It is started by root, so it has to be told on whose behalf.
    c.env("SUDO_USER", record::who());
    unsafe { c.pre_exec(|| { libc::setsid(); Ok(()) }) };
    c.spawn().map(|_| ()).map_err(|e| e.to_string())
}
fn report_to(run: &Path) -> Result<(), String> {
    let f = run.join("log");
    let l = at(&f, fs::create_dir_all(run).and_then(|_| File::create(&f)))?;
    unsafe { libc::dup2(l.as_raw_fd(), 1); libc::dup2(l.as_raw_fd(), 2); }
    println!("pid {}", std::process::id());
    Ok(())
}

pub fn main(a: &[String]) -> Result<i32, String> {
    let m = a.iter().any(|x| x == "-m"); // lines for a program to read
    let edge = a.iter().any(|x| x == "--edge");
    let w: Vec<&str> = a.iter().map(String::as_str).filter(|x| !x.starts_with('-') || *x == "-").collect();
    if let Some(x) = a.iter().find(|x| x.starts_with('-') && !["-", "-m", "--edge"].contains(&x.as_str())) { return Err(format!("unknown option {x}\n{USAGE}")) }
    let (dir, run) = (PathBuf::from(DIR), PathBuf::from(RUN));
    let verb = w.first().copied().unwrap_or("status");
    // Everybody may look. Packages are signed, so an administrator may install them without being asked for a password.
    let looks = matches!(verb, "status" | "check" | "history") || w == ["source"];
    if !looks && !may_administer() { return Err(accounts::Error::NotAllowed.to_string()) }
    let writable = || if std::env::var_os("AMR_VOLATILE").is_some() || !Path::new("/data/home").is_dir() { Err("there is no data partition to keep updates on".to_string()) } else { Ok(()) };
    let branch = |now: &Now| if edge { "edge" } else if m { "current" } else { kernel::branch_of(&now.release) };
    match verb {
        "status" => { status(&dir, m); }
        "selftest" => selftest(),
        "history" => println!("{}", text(dir.join("history"))),
        "source" => match w.get(1) {
            None => println!("{}", source(&dir).unwrap_or_else(|| "none".into())),
            Some(&"-") => { writable()?; let _ = fs::remove_file(dir.join("source")); record::change("update server: the usual one"); }
            Some(s) => {
                writable()?;
                if !s.starts_with("http://") || s.contains(char::is_whitespace) { return Err("the address has to start with http:// (contents are checked by signature)".into()) }
                at(&dir, fs::create_dir_all(&dir).and_then(|_| write_atomic(&dir.join("source"), s.trim_end_matches('/').as_bytes())))?;
                record::change(&format!("update server: {s}"));
            }
        },
        "check" => {
            if let Some(x) = w[1..].iter().find(|w| !["system", "kernel"].contains(w)) { return Err(format!("{x}: choose system or kernel")) }
            let asked = |k: &str| w.len() == 1 || w.contains(&k);
            let st = status(&dir, m);
            let (s, k) = check(&dir, &st, asked("system"), asked("kernel").then(|| branch(&st.now)));
            if m {
                if asked("system") { match &s { Ok((_, r, n)) => { println!("system {} {} {} {}", r.package.release, r.package.size, *n as i32, r.kind); for l in &r.notes { println!("note {l}") } } Err(e) => println!("system-error {e}") } }
                if asked("kernel") { match &k { Ok((_, p, n)) => println!("kernel {} {} {}", p.release, p.size, *n as i32), Err(e) => println!("kernel-error {e}") } }
                println!("checked {}", now_secs());
            } else {
                let again = |p: &Package, y: bool| if failed(&st.slots, p, y) { "; did not work here before" } else { "" };
                if asked("system") { match &s {
                    Ok((_, r, true)) => { println!("available:      system {} ({}, {}{})", r.package.release, r.kind, human(r.package.size), again(&r.package, true)); for l in &r.notes { println!("                {l}") } }
                    Ok(_) => println!("system:         up to date"), Err(e) => println!("system:         {e}"),
                } }
                if asked("kernel") { match &k { Ok((_, p, true)) => println!("available:      kernel {} ({}{})", p.release, human(p.size), again(p, false)), Ok(_) => println!("kernel:         up to date"), Err(e) => println!("kernel:         {e}") } }
                if s.is_ok_and(|s| s.2) || k.is_ok_and(|k| k.2) { println!("Install with: update install{}", if edge { " --edge" } else { "" }) }
            }
        }
        "start" => { writable()?; if busy(&dir) { return Err("another update is running".into()) } let _ = fs::remove_file(run.join("log")); detach(&a[1..])? }
        "install" | "resume" | "worker" => {
            writable()?;
            let _lock = lock(&dir)?;
            let m = m || verb == "worker";
            if verb == "worker" { report_to(&run)? }
            let out = Out::new(m);
            let r = work(&dir, &run, &w[1..], verb == "resume" || w.contains(&"resume"), edge, &out);
            match r {
                Ok(Some(s)) if m => println!("done {}", describe(&s)),
                Ok(Some(s)) => out.log(&format!("{} is installed and will be used after a restart.\nIf it does not start, the version that runs now comes back by itself.", describe(&s))),
                Ok(None) => println!("{}", if m { "done" } else { "Everything is up to date." }),
                Err(e) if m => { println!("error {e}"); return Ok(1) }
                Err(e) => { out.log("Stopped; what has been downloaded is kept. Continue with: update resume"); return Err(e) }
            }
        }
        "pause" => match pid(&run).filter(|_| busy(&dir)) { Some(p) => { unsafe { libc::kill(p, libc::SIGTERM); } } None => return Err("no update is running in the background".into()) },
        "cancel" => { writable()?; let _lock = lock(&dir)?; let _ = fs::remove_file(dir.join("job")); sweep(&dir, &slots(&dir), &[]); println!("the unfinished update has been removed") }
        "rollback" => { writable()?; let _lock = lock(&dir)?; println!("after a restart: {}", rollback(&dir)?) }
        "reset" => { writable()?; let _lock = lock(&dir)?; save(&dir, &[None, None])?; note_by(&dir, "went back by hand: built-in version"); println!("after a restart: built-in version") }
        _ => return Err(USAGE.into()),
    }
    Ok(0)
}

/// Finds out what to install and does it. None when there is nothing to do.
fn work(dir: &Path, run: &Path, what: &[&str], resume: bool, edge: bool, out: &Out) -> Result<Option<Slot>, String> {
    let now = Now::read();
    let mut job = if resume { load_job(dir) } else { vec![] };
    if resume && job.is_empty() { return Err("there is no unfinished update".into()) }
    let host = |now| Host { board: text("/etc/profile") == "sbc", have: text("/lib/modules/dep").lines().filter_map(|l| l.split(' ').next()).map(norm).collect(), now, run: run.into(), unit: Duration::from_secs(1) };
    if resume {
        match install(dir, &host(Now::read()), &job, out) {
            // The servers have moved on since; see what they have now.
            Err(e) if http::gone(&e) => out.log("This version is no longer offered; looking for a newer one"),
            r => return r.map(Some),
        }
    }
    let kinds: Vec<&str> = if resume { job.iter().map(|i| if i.system { "system" } else { "kernel" }).collect() } else { what.iter().copied().filter(|w| ["system", "kernel"].contains(w)).collect() };
    if let Some(x) = what.iter().find(|w| !["system", "kernel", "resume"].contains(w)) { return Err(format!("{x}: choose system or kernel")) }
    let branch = if edge || job.iter().any(|i| kernel::branch_of(&i.package.release) == "edge") { "edge" } else if kinds.contains(&"kernel") { "current" } else { kernel::branch_of(&now.release) };
    out.stage("check", 0, 100);
    let st = Status { now, slots: slots(dir), job: vec![] };
    let asked = |k: &str| kinds.contains(&k);
    let (s, k) = check(dir, &st, kinds.is_empty() || asked("system"), (kinds.is_empty() || asked("kernel")).then_some(branch));
    job.clear();
    // Without names: whatever is newer and has not failed here before. One server being out of reach does not hold up the other.
    match s { Ok((server, r, true)) if asked("system") || (kinds.is_empty() && !failed(&st.slots, &r.package, true)) => job.push(Item { system: true, server, package: r.package }), Err(e) if asked("system") => return Err(e), _ => {} }
    match k { Ok((server, package, true)) if asked("kernel") || (kinds.is_empty() && !failed(&st.slots, &package, false)) => job.push(Item { system: false, server, package }), Err(e) if asked("kernel") => return Err(e), _ => {} }
    if job.is_empty() { let _ = fs::remove_file(dir.join("job")); return Ok(None) }
    install(dir, &host(st.now), &job, out).map(Some)
}

/// `kernel`: the same for the kernel alone.
pub fn kernel_main(a: &[String]) -> Result<i32, String> {
    let w: Vec<&str> = a.iter().map(String::as_str).collect();
    let branch = |b: Option<&&str>| match b { None => Ok(None), Some(b) if repo::BRANCHES.contains(b) => Ok(Some(*b == "edge")), Some(b) => Err(format!("unknown branch {b}; choose from: {}", repo::BRANCHES.join(", "))) };
    let pass = |v: &[&str], edge: bool| main(&v.iter().map(|s| s.to_string()).chain(edge.then(|| "--edge".into())).collect::<Vec<_>>());
    let now_edge = kernel::branch_of(&text("/proc/sys/kernel/osrelease")) == "edge";
    match w.first().copied() {
        None | Some("status") => pass(&["status"], false),
        // For the build script: what to pin.
        Some("resolve") => { let (_, p) = kernel::look(if branch(w.get(1))?.unwrap_or(now_edge) { "edge" } else { "current" })?; println!("release={}\npackage={}\npath={}\nsha256={}", p.release, p.package, p.path, p.sha256); Ok(0) }
        Some("check") => pass(&["check"], branch(w.get(1))?.unwrap_or(now_edge)),
        Some("update") => pass(&["install", "kernel"], branch(w.get(1))?.unwrap_or(now_edge)),
        Some("rollback") => pass(&["rollback"], false),
        Some(_) => Err("usage: kernel [status | check [current|edge] | update [current|edge] | rollback]".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bootstate::LINE;
    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("sigeros-update-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }
    fn now(boot: &str) -> Now { Now { release: "6.18.70-current-arm64".into(), factory: "6.18.70-current-arm64".into(), name: "SigerOS".into(), version: "0.2.0".into(), build: 100, image: 100, boot: boot.into() } }
    fn slot(mark: Mark, k: Option<&str>, y: Option<(&str, u64)>) -> Slot {
        let s = Sum { len: 1, crc: 2 };
        Slot { mark, kernel: k.map(|r| Kernel { release: r.into(), kernel: s, drivers: s }), system: y.map(|(v, build)| System { version: v.into(), build, sum: s }) }
    }

    #[test] fn state_file() {
        let d = temp("state");
        let a = slot(Mark::New, Some("7.3.10-edge-arm64"), Some(("0.2.1", 200)));
        for s in [[Some(a.clone()), None], [None, Some(a.clone())], [None, None], [Some(a.clone()), Some(a.clone())]] {
            save(&d, &s).unwrap();
            assert_eq!(fs::metadata(d.join("state")).unwrap().len(), 2 * LINE as u64);
            assert_eq!(slots(&d), s);
        }
        fs::write(d.join("state"), "garbage\0\nmore").unwrap();
        assert_eq!(slots(&d), [None, None]);
    }
    #[test] fn what_an_update_builds_on() {
        use Mark::*;
        let (k, y) = (Some("7.3.10-edge-arm64"), Some(("0.2.1", 200)));
        let f = |a: Option<Slot>, b: Option<Slot>, boot: &str| foundation(&[a, b], &now(boot));
        assert_eq!(f(None, None, "builtin").unwrap(), (EMPTY, None));
        // A working one is kept to go back to; one that was never started is added to.
        let good = slot(Good, k, None);
        assert_eq!(f(Some(good.clone()), None, "updated").unwrap(), (good.clone(), Some(good.clone())));
        assert_eq!(f(Some(slot(New, None, y)), Some(good.clone()), "updated").unwrap(), (slot(New, None, y), Some(good.clone())));
        // A failed one is never built on.
        assert_eq!(f(Some(slot(Bad, k, y)), Some(good.clone()), "previous").unwrap(), (good.clone(), Some(good.clone())));
        assert_eq!(f(Some(slot(Bad, k, y)), None, "builtin").unwrap(), (EMPTY, None));
        assert!(f(Some(slot(Try, k, y)), None, "trial").is_err());
        // Chosen by hand in the boot menu.
        assert_eq!(f(Some(slot(Good, k, y)), Some(good.clone()), "builtin").unwrap(), (EMPTY, None));
        assert_eq!(f(Some(slot(Good, k, y)), Some(good.clone()), "previous").unwrap(), (good.clone(), Some(good)));
        // Overtaken by a newer image.
        assert_eq!(f(Some(slot(Good, k, Some(("0.1.9", 100)))), None, "updated").unwrap().0, slot(Good, k, None));
    }
    #[test] fn what_the_next_start_uses() {
        use Mark::*;
        let y = |v, b| slot(Good, None, Some((v, b)));
        let u = |a: Option<Slot>, b: Option<Slot>, n: Now| upcoming(&[a, b], &n);
        let running = |boot: &str, build| Now { build, ..now(boot) };
        assert_eq!(u(None, None, now("builtin")), None);
        assert_eq!(u(Some(Slot { mark: New, ..y("0.2.1", 200) }), None, now("builtin")).unwrap(), "system 0.2.1");
        assert_eq!(u(Some(Slot { mark: Try, ..y("0.2.1", 200) }), None, running("trial", 200)), None);
        assert_eq!(u(Some(y("0.2.1", 200)), None, running("updated", 200)), None);
        // After going back by hand the newer one still runs, until the restart.
        assert_eq!(u(None, None, running("updated", 200)).unwrap(), "built-in version");
        assert_eq!(u(Some(y("0.2.1", 200)), None, running("updated", 300)).unwrap(), "system 0.2.1");
        assert_eq!(u(Some(Slot { mark: Bad, ..y("0.2.2", 300) }), Some(y("0.2.1", 200)), running("previous", 200)), None);
        assert_eq!(u(Some(slot(Good, Some("7.3.10-edge-arm64"), None)), None, now("updated")).unwrap(), "kernel 7.3.10-edge-arm64");
    }
    #[test] fn going_back() {
        use Mark::*;
        let d = temp("back");
        let (a, b) = (slot(Good, None, Some(("0.2.2", 300))), slot(Good, None, Some(("0.2.1", 200))));
        save(&d, &[Some(a.clone()), Some(b.clone())]).unwrap();
        assert_eq!(rollback(&d).unwrap(), "system 0.2.1");
        assert_eq!(slots(&d), [Some(b.clone()), None]);
        assert_eq!(rollback(&d).unwrap(), "built-in version");
        assert!(rollback(&d).is_err());
        save(&d, &[Some(Slot { mark: Bad, ..a }), Some(b)]).unwrap();
        assert_eq!(rollback(&d).unwrap(), "built-in version");
        assert_eq!(text(d.join("history")).lines().count(), 3);
    }
    #[test] fn job_file() {
        let d = temp("job");
        let p = Package { release: "0.2.1".into(), package: "0.2.1".into(), path: "pool/x.deb".into(), size: 9, sha256: "ab".repeat(32) };
        let job = vec![Item { system: true, server: "http://x/y".into(), package: p.clone() }, Item { system: false, server: "http://z".into(), package: p }];
        save_job(&d, &job).unwrap();
        assert_eq!(load_job(&d), job);
        assert_eq!(job[0].servers().len(), 1);
        assert_eq!(job[1].servers().len(), 1 + repo::MIRRORS.len());
        // Everything in it is installed already.
        let y = slot(Mark::New, Some("0.2.1"), Some(("0.2.1", 200)));
        save(&d, &[Some(Slot { kernel: None, ..y.clone() }), None]).unwrap();
        assert_eq!(load_job(&d), job);
        save(&d, &[Some(y), None]).unwrap();
        assert_eq!(load_job(&d), []);
        save(&d, &[None, None]).unwrap();
        fs::write(d.join("job"), text(d.join("job")).replacen("0.2.1", "../x", 1)).unwrap();
        assert_eq!(load_job(&d), []);
    }
    #[test] fn only_unused_files_are_swept() {
        use Mark::*;
        let d = temp("sweep");
        fs::create_dir_all(d.join("download")).unwrap();
        let s = [Some(slot(Bad, Some("9-bad"), None)), Some(slot(Good, Some("7-good"), Some(("0.2.1", 200))))];
        for f in ["kernel-7-good", "drivers-7-good", "system-0.2.1-200", "kernel-9-bad", "drivers-9-bad", "system-0.2.0-100", "kernel-7.tmp~", "state", "history", "download/old.deb", "download/old.part"] { fs::write(d.join(f), "x").unwrap() }
        sweep(&d, &s, &[]);
        let mut left: Vec<String> = fs::read_dir(&d).unwrap().flatten().map(|f| f.file_name().to_string_lossy().into_owned()).collect();
        left.sort();
        assert_eq!(left, ["download", "drivers-7-good", "history", "kernel-7-good", "state", "system-0.2.1-200"]);
        assert_eq!(fs::read_dir(d.join("download")).unwrap().count(), 0);
    }
    #[test] fn overlay_has_its_directories_first() {
        let files = BTreeMap::from([("bin/amros".to_string(), vec![1, 2, 3]), ("usr/share/doc/x".to_string(), vec![4])]);
        let c = String::from_utf8_lossy(&overlay(&files, 5)).into_owned();
        let at = |s: &str| c.find(&format!("{s}\0")).unwrap_or_else(|| panic!("{s} is missing"));
        assert!(at("usr") < at("usr/share") && at("usr/share") < at("usr/share/doc") && at("usr/share/doc") < at("usr/share/doc/x") && at("bin") < at("bin/amros"));
    }
}
