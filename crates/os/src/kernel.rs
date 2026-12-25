// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! Kernels from Armbian: finding the newest, and taking from its package what this computer needs.
//! Installing one, and going back, is the business of update.rs.
use crate::http;
use bootstate::{Kernel, Sum};
use desktop::app::now_secs;
use kpkg::drivers::{likely, Cpio, Tree};
use kpkg::repo::{self, Package};
use kpkg::{deb, pgp};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::Path;

pub fn branch_of(release: &str) -> &'static str { if release.contains("-edge-") { "edge" } else { "current" } }

/// The package index of a server, checked against the signature, and the address that answered.
pub fn index(server: &str, suite: &str, key: &str) -> Result<(String, String), String> {
    let r = http::get(&format!("{server}/{suite}/InRelease"))?;
    // Later requests go to the same server, so that all parts are of the same age.
    let base = r.url.strip_suffix(&format!("/{suite}/InRelease")).unwrap_or(server).to_string();
    let mut t = String::new();
    r.body.take(4 << 20).read_to_string(&mut t).map_err(|e| e.to_string())?;
    let (size, sum) = repo::index_of(&t, key)?;
    if suite == repo::SYSTEM_SUITE { repo::in_time(&t, key, now_secs().max(0) as u64)? }
    if size > 32 << 20 { return Err("the package index is too large".into()) }
    let mut gz = vec![];
    http::get(&format!("{base}/{suite}/{}", repo::INDEX))?.body.take(size).read_to_end(&mut gz).map_err(|e| e.to_string())?;
    repo::check(&gz, &sum)?;
    Ok((base, repo::unzip(&gz)?))
}

/// The newest kernel of a branch and the server that has it.
pub fn look(branch: &str) -> Result<(String, Package), String> {
    let mut last = String::new();
    for m in repo::MIRRORS {
        match index(m, repo::SUITE, pgp::ARMBIAN).and_then(|(base, t)| Ok((base, repo::newest(&t, branch)?))) { Ok(r) => return Ok(r), Err(e) => last = format!("{m}: {e}") }
    }
    Err(last)
}

struct Meter<'a, R> { r: R, n: u64, size: u64, say: &'a dyn Fn(u64, u64) }
impl<R: Read> Read for Meter<'_, R> {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> { let k = self.r.read(b)?; self.n += k as u64; (self.say)(self.n, self.size); Ok(k) }
}

fn holds(d: &[u8], what: &str) -> bool { d.windows(what.len()).any(|w| w == what.as_bytes()) }

/// Refuses what could not start here, or not find its disk, before it gets anywhere near the boot program.
fn sound(kernel: &[u8], release: &str) -> Result<(), String> {
    if !kernel.starts_with(b"MZ") { return Err("this kernel cannot be started by UEFI".into()) }
    if kernel.get(56..60) != Some(b"ARMd") { return Err("this kernel is not for ARM64".into()) }
    if !holds(kernel, &format!("Linux version {release} ")) { return Err(format!("this kernel is not {release}")) }
    Ok(())
}

/// The kernel, and an archive with the drivers this computer's image would carry.
pub fn unpack(file: &Path, release: &str, board: bool, have: &BTreeSet<String>, say: &dyn Fn(u64, u64)) -> Result<(Vec<u8>, Vec<u8>), String> {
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
    sound(&kernel, release)?;
    let (dep, alias) = (take(format!("{root}modules.dep"))?, take(format!("{root}modules.alias"))?);
    let tree = Tree::parse(&String::from_utf8_lossy(&dep), &String::from_utf8_lossy(&alias)).ok_or("the driver list is damaged")?;
    let (mods, _) = tree.choose(board);
    // Without a disk driver nothing else could be mended from within.
    if !mods.contains("virtio_blk") && !mods.contains("nvme") { return Err("the package has no usable drivers".into()) }
    let lacking: BTreeSet<String> = mods.iter().map(|m| format!("{root}{}", tree.dep[m].0)).filter(|p| !got.contains_key(p)).collect();
    if !lacking.is_empty() { deb::files(open()?, &mut |p| lacking.contains(&short(p)), &mut |p, d| { got.insert(short(p), d); }).map_err(e)? }
    let mut c = Cpio::new(0);
    tree.pack(&mods, &mut c, |p| {
        let d = got.remove(&format!("{root}{p}")).ok_or(format!("{p} is missing from the package"))?;
        // A driver for another kernel is refused at start, and with it perhaps the disk.
        if holds(&d, &format!("vermagic={release} ")) { Ok(d) } else { Err(format!("{p} is for another kernel")) }
    })?;
    Ok((kernel, c.finish()))
}

/// The kernel as the boot program reads it: its size, then the compressed contents.
pub fn pack(kernel: &[u8]) -> Result<Vec<u8>, String> {
    let z = ruzstd::encoding::compress_to_vec(kernel, ruzstd::encoding::CompressionLevel::Fastest);
    // The boot program uses the same decoder; better to find a problem now than then.
    let mut back = Vec::with_capacity(kernel.len());
    if ruzstd::decoding::FrameDecoder::new().decode_all_to_vec(&z, &mut back).is_err() || back != kernel { return Err("the packed kernel does not unpack".into()) }
    Ok([&(kernel.len() as u64).to_le_bytes()[..], &z].concat())
}

pub fn parts(release: &str, kernel: &[u8], drivers: &[u8]) -> Kernel { Kernel { release: release.into(), kernel: Sum::of(kernel), drivers: Sum::of(drivers) } }

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn unsound_kernels() {
        let mut k = vec![0u8; 4096];
        k[..2].copy_from_slice(b"MZ");
        k[56..60].copy_from_slice(b"ARMd");
        k[100..130].copy_from_slice(b"Linux version 7.3.10-edge-arm6");
        assert!(sound(&k, "7.3.10-edge-arm64").is_err());
        k[100..133].copy_from_slice(b"Linux version 7.3.10-edge-arm64 (");
        assert!(sound(&k, "7.3.10-edge-arm64").is_ok() && sound(&k, "7.3.1").is_err());
        k[56] = 0;
        assert!(sound(&k, "7.3.10-edge-arm64").is_err() && sound(b"", "x").is_err());
    }
    /// Needs the package: AMR_DEB=file AMR_RELEASE=name cargo test --release -p os real_package
    #[test] fn real_package() {
        let (Ok(f), Ok(r)) = (std::env::var("AMR_DEB"), std::env::var("AMR_RELEASE")) else { return };
        for board in [false, true] {
            let t = std::time::Instant::now();
            let (k, d) = unpack(Path::new(&f), &r, board, &BTreeSet::new(), &|_, _| {}).unwrap();
            println!("board {board}: kernel {} -> {}, drivers {}, {:?}", k.len(), pack(&k).unwrap().len(), d.len(), t.elapsed());
        }
    }
}
