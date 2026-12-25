//! `kernel`: replace the kernel by a newer one from Armbian, and go back.
//!
//! The kernel in the image is never touched. A new one goes to the data partition with a state file; the boot
//! program marks it "try" before starting it, and `confirm` below marks it "good" once the desktop has stayed up.
//! If that did not happen, the next start uses the previous kernel again.
use crate::http;
use desktop::app::{human, write_atomic};
use kpkg::drivers::{likely, norm, Cpio, Tree};
use kpkg::repo::{self, Package};
use kpkg::sha2::{Digest, Sha256};
use kpkg::{crc32, deb, hex, STATE_LEN};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

const DIR: &str = "/data/boot";

/// One of the two lines of the state file: the kernel to start, then the one that worked before it.
#[derive(Clone, Debug, PartialEq)]
pub struct Slot { pub mark: String, pub release: String, kernel: (usize, u32), drivers: (usize, u32) }

impl Slot {
    fn line(s: Option<&Slot>) -> String {
        let t = s.map_or("none".into(), |s| format!("{:<4} {} {} {:08x} {} {:08x}", s.mark, s.release, s.kernel.0, s.kernel.1, s.drivers.0, s.drivers.1));
        format!("{t:<w$}\n", w = STATE_LEN - 1)
    }
    fn parse(l: &str) -> Option<Slot> {
        let w: Vec<&str> = l.split_whitespace().collect();
        let [mark, release, a, b, c, d] = w[..] else { return None };
        let crc = |s| u32::from_str_radix(s, 16).ok();
        Some(Slot { mark: mark.into(), release: release.into(), kernel: (a.parse().ok()?, crc(b)?), drivers: (c.parse().ok()?, crc(d)?) })
    }
}

fn slots(dir: &Path) -> [Option<Slot>; 2] {
    let t = fs::read_to_string(dir.join("state")).unwrap_or_default();
    let mut l = t.lines().map(Slot::parse);
    [l.next().flatten(), l.next().flatten()]
}
fn save(dir: &Path, s: &[Option<Slot>; 2]) -> Result<(), String> {
    write_atomic(&dir.join("state"), (Slot::line(s[0].as_ref()) + &Slot::line(s[1].as_ref())).as_bytes()).map_err(|e| format!("{}: {e}", dir.display()))
}

fn text(p: &str) -> String { fs::read_to_string(p).unwrap_or_default().trim().to_string() }
pub fn running() -> String { text("/proc/sys/kernel/osrelease") }
fn branch_of(release: &str) -> &str { if release.contains("-edge-") { "edge" } else { "current" } }

/// Called by init while a new kernel is on trial and the system is evidently working.
#[cfg(target_os = "linux")]
pub fn confirm() -> bool {
    let d = Path::new(DIR);
    let mut s = slots(d);
    let Some(a) = s[0].as_mut().filter(|a| a.mark == "try" && a.release == running()) else { return false };
    a.mark = "good".into();
    match save(d, &s) { Ok(()) => { unsafe { libc::sync() }; true } Err(e) => { eprintln!("kernel: {e}"); false } }
}

/// The signed index and the server it came from.
fn look(branch: &str) -> Result<(String, Package), String> {
    let mut last = String::new();
    for m in repo::MIRRORS {
        let one = || -> Result<(String, Package), String> {
            let r = http::get(&format!("{m}/{}/InRelease", repo::SUITE))?;
            // Later requests go to the same server, so that all parts are of the same age.
            let base = r.url.strip_suffix(&format!("/{}/InRelease", repo::SUITE)).unwrap_or(m).to_string();
            let mut t = String::new();
            r.body.take(4 << 20).read_to_string(&mut t).map_err(|e| e.to_string())?;
            let (size, sum) = repo::index_of(&t)?;
            if size > 32 << 20 { return Err("the package index is too large".into()) }
            let mut gz = vec![];
            http::get(&format!("{base}/{}/{}", repo::SUITE, repo::INDEX))?.body.take(size).read_to_end(&mut gz).map_err(|e| e.to_string())?;
            repo::check(&gz, &sum)?;
            Ok((base, repo::newest(&repo::unzip(&gz)?, branch)?))
        };
        match one() { Ok(r) => return Ok(r), Err(e) => last = format!("{m}: {e}") }
    }
    Err(last)
}

fn fetch(base: &str, p: &Package, to: &Path, say: &dyn Fn(&str, u64)) -> Result<(), String> {
    let mut last = String::new();
    for m in std::iter::once(base).chain(repo::MIRRORS) {
        let one = || -> Result<(), String> {
            let mut r = http::get(&format!("{m}/{}", p.path))?.body.take(p.size + 1);
            let mut f = File::create(to).map_err(|e| format!("{}: {e}", to.display()))?;
            let (mut hash, mut buf, mut n) = (Sha256::new(), vec![0; 1 << 17], 0u64);
            loop {
                let k = r.read(&mut buf).map_err(|e| e.to_string())?;
                if k == 0 { break }
                hash.update(&buf[..k]);
                f.write_all(&buf[..k]).map_err(|e| e.to_string())?;
                n += k as u64;
                say("download", n * 100 / p.size.max(1));
            }
            if n < p.size { return Err("the download was cut short".into()) }
            if n != p.size || hex(&hash.finalize()) != p.sha256 { return Err("contents do not match the signed index".into()) }
            Ok(())
        };
        match one() { Ok(()) => return Ok(()), Err(e) => last = format!("{m}: {e}") }
    }
    Err(last)
}

struct Meter<'a, R> { r: R, n: u64, size: u64, say: &'a dyn Fn(&str, u64) }
impl<R: Read> Read for Meter<'_, R> {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> { let k = self.r.read(b)?; self.n += k as u64; (self.say)("unpack", self.n * 100 / self.size.max(1)); Ok(k) }
}

/// The kernel, and an archive with the drivers this computer's image would carry.
fn unpack(file: &Path, release: &str, board: bool, have: &BTreeSet<String>, say: &dyn Fn(&str, u64)) -> Result<(Vec<u8>, Vec<u8>), String> {
    let e = |e: io::Error| format!("{}: {e}", file.display());
    let size = fs::metadata(file).map_err(e)?.len();
    let open = || File::open(file).map(|r| Meter { r: io::BufReader::new(r), n: 0, size, say }).map_err(e);
    let root = format!("lib/modules/{release}/");
    let vmlinuz = format!("boot/vmlinuz-{release}");
    let mut got: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    // In newer packages /lib has become /usr/lib.
    let short = |p: &str| p.strip_prefix("usr/").unwrap_or(p).to_string();
    let mut want = |p: &str| { let p = short(p); p == vmlinuz || p.strip_prefix(&root).is_some_and(|q| q == "modules.dep" || q == "modules.alias" || (q.ends_with(".ko") && likely(q, board, have))) };
    deb::files(open()?, &mut want, &mut |p, d| { got.insert(short(p), d); }).map_err(e)?;
    let mut take = |p: String| got.remove(&p).ok_or(format!("{p} is missing from the package"));
    let kernel = take(vmlinuz.clone())?;
    if !kernel.starts_with(b"MZ") { return Err("this kernel cannot be started by UEFI".into()) }
    let (dep, alias) = (take(format!("{root}modules.dep"))?, take(format!("{root}modules.alias"))?);
    let tree = Tree::parse(&String::from_utf8_lossy(&dep), &String::from_utf8_lossy(&alias)).ok_or("the driver list is damaged")?;
    let (mods, _) = tree.choose(board);
    // Without a disk driver nothing else could be mended from within.
    if !mods.contains("virtio_blk") && !mods.contains("nvme") { return Err("the package has no usable drivers".into()) }
    let lacking: BTreeSet<String> = mods.iter().map(|m| format!("{root}{}", tree.dep[m].0)).filter(|p| !got.contains_key(p)).collect();
    if !lacking.is_empty() { deb::files(open()?, &mut |p| lacking.contains(&short(p)), &mut |p, d| { got.insert(short(p), d); }).map_err(e)? }
    let mut c = Cpio::new(0);
    tree.pack(&mods, &mut c, |p| got.remove(&format!("{root}{p}")).ok_or(format!("{p} is missing from the package")))?;
    Ok((kernel, c.finish()))
}

fn put(p: &Path, d: &[u8]) -> Result<(usize, u32), String> { write_atomic(p, d).map_err(|e| format!("{}: {e}", p.display()))?; Ok((d.len(), crc32(d))) }

fn room(dir: &Path) -> u64 {
    let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
    let Ok(c) = std::ffi::CString::new(dir.to_string_lossy().as_bytes()) else { return 0 };
    if unsafe { libc::statvfs(c.as_ptr(), &mut s) } == 0 { s.f_bavail as u64 * s.f_frsize as u64 } else { 0 }
}

fn install(dir: &Path, base: &str, p: &Package, board: bool, have: &BTreeSet<String>, now: &str, say: &dyn Fn(&str, u64)) -> Result<(), String> {
    let e = |e: io::Error| format!("{}: {e}", dir.display());
    fs::create_dir_all(dir).map_err(e)?;
    let lock = File::create(dir.join("lock")).map_err(e)?;
    if unsafe { libc::flock(std::os::fd::AsRawFd::as_raw_fd(&lock), libc::LOCK_EX | libc::LOCK_NB) } != 0 { return Err("another update is running".into()) }
    let names = |r: &str| [format!("kernel-{r}"), format!("drivers-{r}")];
    let mut s = slots(dir);
    // Keep what runs now and what is known to work; the rest makes room.
    let keep: Vec<String> = s.iter().flatten().filter(|s| s.mark == "good" || s.release == now).flat_map(|s| names(&s.release)).collect();
    for f in fs::read_dir(dir).map_err(e)?.flatten() {
        let n = f.file_name().to_string_lossy().into_owned();
        if (n.starts_with("kernel-") || n.starts_with("drivers-") || n == "download") && !keep.contains(&n) { let _ = fs::remove_file(f.path()); }
    }
    let need = p.size + (64 << 20);
    if room(dir) < need { return Err(format!("not enough space: {} needed", human(need))) }
    let file = dir.join("download");
    let r = fetch(base, p, &file, say).and_then(|_| unpack(&file, &p.release, board, have, say));
    let _ = fs::remove_file(&file);
    let (kernel, drivers) = r?;
    say("pack", 0);
    let z = ruzstd::encoding::compress_to_vec(&kernel[..], ruzstd::encoding::CompressionLevel::Fastest);
    // The boot program uses the same decoder; better to find a problem now than then.
    let mut back = Vec::with_capacity(kernel.len());
    if ruzstd::decoding::FrameDecoder::new().decode_all_to_vec(&z, &mut back).is_err() || back != kernel { return Err("the packed kernel does not unpack".into()) }
    let packed = [&(kernel.len() as u64).to_le_bytes()[..], &z].concat();
    say("pack", 60);
    let [k, d] = names(&p.release);
    let new = Slot { mark: "new".into(), release: p.release.clone(), kernel: put(&dir.join(k), &packed)?, drivers: put(&dir.join(d), &drivers)? };
    unsafe { libc::sync() };
    if s[0].as_ref().is_some_and(|a| a.mark == "good" && a.release != p.release) { s[1] = s[0].take() }
    if s[1].as_ref().is_some_and(|b| b.release == p.release) { s[1] = None }
    s[0] = Some(new);
    save(dir, &s)?;
    unsafe { libc::sync() };
    say("pack", 100);
    Ok(())
}

pub fn main(a: &[String]) -> Result<i32, String> {
    let m = a.iter().any(|x| x == "-m"); // lines for a program to read
    let w: Vec<&str> = a.iter().map(String::as_str).filter(|x| *x != "-m").collect();
    let now = running();
    let dir = PathBuf::from(DIR);
    let branch = |i: usize| -> Result<&str, String> {
        let b = w.get(i).copied().unwrap_or(branch_of(&now));
        if repo::BRANCHES.contains(&b) { Ok(b) } else { Err(format!("unknown branch {b}; choose from: {}", repo::BRANCHES.join(", "))) }
    };
    let status = || {
        let s = slots(&dir);
        let ours = text("/etc/kernel-release");
        let mark = |k: &str| s[0].as_ref().filter(|a| a.mark == k).map(|a| a.release.clone());
        if m { println!("running {now}\nfactory {ours}") } else { println!("running:   {now}\nbuilt in:  {ours}") }
        if let Some(r) = mark("new") { println!("{}{r}", if m { "pending " } else { "after restart: " }) }
        if let Some(r) = mark("bad") { println!("{}{r}", if m { "bad " } else { "failed to start, not used: " }) }
        s
    };
    match w.first().copied() {
        None | Some("status") => { status(); }
        // For the build script: what to pin.
        Some("resolve") => { let (_, p) = look(branch(1)?)?; println!("release={}\npackage={}\npath={}\nsha256={}", p.release, p.package, p.path, p.sha256) }
        Some("check") => {
            let (_, p) = look(branch(1)?)?;
            let s = status();
            let have = s[0].as_ref().is_some_and(|a| a.release == p.release && a.mark == "new");
            let newer = !have && (branch_of(&now) != branch_of(&p.release) || repo::numbers(&p.release) > repo::numbers(&now));
            if m { println!("latest {}\nsize {}\nnewer {}", p.release, p.size, newer as i32) }
            else if newer { println!("available: {} ({} to download); install it with: kernel update {}", p.release, human(p.size), branch_of(&p.release)) }
            else { println!("nothing newer in this branch") }
        }
        Some("update") => {
            if std::env::var_os("AMR_VOLATILE").is_some() || !Path::new("/data/home").is_dir() { return Err("there is no data partition to keep a kernel on".into()) }
            let (base, p) = look(branch(1)?)?;
            if p.release == now { println!("{}", if m { format!("done {now}") } else { format!("{now} is already running") }); return Ok(0) }
            if branch_of(&p.release) == branch_of(&now) && repo::numbers(&p.release) < repo::numbers(&now) { return Err(format!("{} is older than the running kernel", p.release)) }
            if !m { println!("{}: {}", p.release, human(p.size)) }
            let shown = std::cell::Cell::new(("", 101));
            let say = |stage: &str, pct: u64| {
                let stage = match stage { "download" => "download", "unpack" => "unpack", _ => "pack" };
                let pct = pct.min(100);
                if shown.get() == (stage, pct) { return }
                shown.set((stage, pct));
                if m { println!("stage {stage} {pct}") } else { print!("\r{stage} {pct}%   ") }
                let _ = io::stdout().flush();
            };
            let have = text("/lib/modules/dep").lines().filter_map(|l| l.split(' ').next()).map(norm).collect();
            install(&dir, &base, &p, text("/etc/profile") == "sbc", &have, &now, &say)?;
            if m { println!("done {}", p.release) } else { println!("\r{} is installed and will be used after a restart.\nIf it does not start, the previous kernel comes back by itself.", p.release) }
        }
        Some("rollback") => {
            if slots(&dir) == [None, None] { println!("the built-in kernel is already the one that is used"); return Ok(0) }
            save(&dir, &[None, None])?;
            unsafe { libc::sync() };
            println!("the built-in kernel will be used after a restart");
        }
        Some(_) => return Err("usage: kernel [status | check [current|edge] | update [current|edge] | rollback]".into()),
    }
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn state_file() {
        let d = std::env::temp_dir().join(format!("amr-state-{}", std::process::id()));
        let a = Slot { mark: "new".into(), release: "7.3.10-edge-arm64".into(), kernel: (15_000_000, 0xabc), drivers: (4_000_000, 0xffff_ffff) };
        for s in [[Some(a.clone()), None], [None, Some(a.clone())], [None, None], [Some(a.clone()), Some(a.clone())]] {
            save(&d, &s).unwrap();
            assert_eq!(fs::metadata(d.join("state")).unwrap().len(), 2 * STATE_LEN as u64);
            assert_eq!(slots(&d), s);
        }
        fs::write(d.join("state"), "garbage\0\nmore").unwrap();
        assert_eq!(slots(&d), [None, None]);
        fs::remove_dir_all(d).unwrap();
    }
    /// Needs the package: AMR_DEB=file cargo test --release -p os real_package
    #[test] fn real_package() {
        let (Ok(f), Ok(r)) = (std::env::var("AMR_DEB"), std::env::var("AMR_RELEASE")) else { return };
        for board in [false, true] {
            let t = std::time::Instant::now();
            let (k, d) = unpack(Path::new(&f), &r, board, &BTreeSet::new(), &|_, _| {}).unwrap();
            let z = ruzstd::encoding::compress_to_vec(&k[..], ruzstd::encoding::CompressionLevel::Fastest);
            println!("board {board}: kernel {} -> {}, drivers {}, {:?}", k.len(), z.len(), d.len(), t.elapsed());
        }
    }
}
