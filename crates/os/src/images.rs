// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! Programs that are too large to be unpacked into memory bring their files as one squashfs image,
//! `/usr/lib/<package>/<name>.squashfs`, which is mounted on `/usr/lib/<package>/<name>`. Only what is used is then
//! read, and it leaves memory again when something else needs the room.
//!
//! There is one operation, [`sync`]: make what is mounted match what is installed. It runs after every command that
//! changes packages, whether that worked or not, and once at the start.
use std::path::{Path, PathBuf};

/// The kernel reads an image with all its rights, and a damaged one could turn that against it. A package from the
/// App Store can otherwise do no more than its user, so only these get their images mounted.
const ALLOWED: [&str; 1] = ["nyepok"];

/// Where the image at this path of a package is mounted, if it is one.
fn place(package: &str, path: &str) -> Option<PathBuf> {
    let name = path.strip_prefix("usr/lib/")?.strip_prefix(package)?.strip_prefix('/')?.strip_suffix(".squashfs")?;
    (ALLOWED.contains(&package) && !name.is_empty() && !name.contains('/') && !name.starts_with('.')).then(|| Path::new("/usr/lib").join(package).join(name))
}

/// The installer keeps large files in `<package>.d` on the disk and leaves a link in their place. This is the name of the
/// file such a link means. Where it leads to otherwise does not matter: programs may see that folder somewhere else.
fn kept(package: &str, link: &Path) -> Option<PathBuf> {
    let dir = format!("{package}.d");
    (link.parent()?.file_name()? == dir.as_str()).then(|| Some(Path::new(&dir).join(link.file_name()?)))?
}

/// The images that are mounted, from `/proc/self/mountinfo`: the number of the device, and where.
fn mounted(info: &str) -> Vec<(String, PathBuf)> {
    info.lines().filter_map(|l| {
        let (a, b) = l.split_once(" - ")?;
        let mut a = a.split(' ');
        let (dev, on) = (a.nth(2)?, a.nth(1)?);
        let mut b = b.split(' ');
        (b.next()? == "squashfs" && b.next()?.starts_with("/dev/loop") && on.starts_with("/usr/lib/")).then(|| (dev.to_string(), PathBuf::from(on)))
    }).collect()
}

#[cfg(not(target_os = "linux"))] pub fn sync() -> Vec<String> { vec![] }
#[cfg(target_os = "linux")] pub use linux::{detach, sync};

#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use crate::{disk, dpkg};
    use std::fs::{self, File};
    use std::io;
    use std::os::fd::AsRawFd;
    use std::os::unix::fs::MetadataExt;

    #[repr(C)] struct LoopInfo { device: u64, inode: u64, rdevice: u64, offset: u64, limit: u64, number: u32, encrypt: u32, key_size: u32, flags: u32, file: [u8; 64], crypt: [u8; 64], key: [u8; 32], init: [u64; 2] }
    #[repr(C)] struct LoopConfig { fd: u32, block: u32, info: LoopInfo, reserved: [u64; 8] }
    const CTL_GET_FREE: u32 = 0x4C82;
    const CONFIGURE: u32 = 0x4C0A;
    /// The device goes away by itself once nothing is mounted from it.
    const READ_ONLY_AUTOCLEAR: u32 = 1 | 4;

    fn now() -> Vec<(String, PathBuf)> { mounted(&fs::read_to_string("/proc/self/mountinfo").unwrap_or_default()) }

    /// The file behind an image, always taken from where root keeps it; no other link is followed.
    fn file(s: &deb::System, package: &str, path: &str) -> io::Result<PathBuf> {
        let (p, no) = (Path::new("/").join(path), |e: &str| Err(io::Error::other(e.to_string())));
        if !p.parent().is_some_and(|d| fs::symlink_metadata(d).is_ok_and(|m| m.is_dir())) { return no("its folder is a link") }
        let real = if fs::symlink_metadata(&p)?.is_symlink() { match kept(package, &fs::read_link(&p)?) { Some(f) => s.store().join(f), None => return no("it is a link to somewhere else") } } else { p };
        let m = fs::symlink_metadata(&real)?;
        if !m.is_file() || m.uid() != 0 || m.mode() & 0o022 != 0 { return no("somebody other than root could change it") }
        Ok(real)
    }

    fn attach(image: &Path, on: &Path) -> io::Result<()> {
        if fs::symlink_metadata(on).is_ok_and(|m| !m.is_dir()) { return Err(io::Error::other("something else is in its place")) }
        fs::create_dir_all(on)?;
        let (image, control) = (File::open(image)?, File::options().read(true).write(true).open("/dev/loop-control")?);
        let mut c: LoopConfig = unsafe { std::mem::zeroed() };
        c.fd = image.as_raw_fd() as u32;
        c.info.flags = READ_ONLY_AUTOCLEAR;
        let mut tries = 0;
        let (dev, _open) = loop {
            let n = unsafe { libc::ioctl(control.as_raw_fd(), CTL_GET_FREE as _) };
            if n < 0 { return Err(io::Error::last_os_error()) }
            let dev = format!("/dev/loop{n}");
            let f = File::open(&dev)?;
            if unsafe { libc::ioctl(f.as_raw_fd(), CONFIGURE as _, &c) } == 0 { break (dev, f) }
            let e = io::Error::last_os_error();
            // Somebody else took the free one in between.
            tries += 1;
            if e.raw_os_error() != Some(libc::EBUSY) || tries == 8 { return Err(e) }
        };
        let on = on.to_str().ok_or_else(|| io::Error::other("its name is not text"))?;
        disk::mount(&dev, on, "squashfs", libc::MS_RDONLY | libc::MS_NOSUID | libc::MS_NODEV, "")
    }

    /// Programs that are running keep what they have open.
    fn release(on: &Path) -> io::Result<()> {
        let p = std::ffi::CString::new(on.as_os_str().as_encoded_bytes()).map_err(io::Error::other)?;
        if unsafe { libc::umount2(p.as_ptr(), libc::MNT_DETACH) } != 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
    }

    /// Mount the images of installed packages, and let go of those that were replaced or removed. Returns what went wrong.
    pub fn sync() -> Vec<String> {
        let _lock = dpkg::lock();
        let (s, mut wrong, mut wanted) = (dpkg::system(), vec![], vec![]);
        for c in s.installed() {
            for f in s.files(c.name()) {
                let Some(on) = place(c.name(), &f) else { continue };
                match file(&s, c.name(), &f) { Ok(image) => wanted.push((image, on)), Err(e) => wrong.push(format!("/{f}: {e}")) }
            }
        }
        for (dev, on) in now() {
            // A file that was deleted since has " (deleted)" after its name here, and so is never the wanted one.
            let from = fs::read_to_string(format!("/sys/dev/block/{dev}/loop/backing_file")).unwrap_or_default();
            if let Some(i) = wanted.iter().position(|w| w.1 == on && w.0 == Path::new(from.trim_end_matches('\n'))) { wanted.remove(i); continue }
            if let Err(e) = release(&on) { wrong.push(format!("{}: {e}", on.display())); continue }
            // The installer could not remove these while something was mounted; they stay if anything is left in them.
            if fs::remove_dir(&on).is_ok() { if let Some(d) = on.parent() { let _ = fs::remove_dir(d); } }
        }
        for (image, on) in wanted { if let Err(e) = attach(&image, &on) { wrong.push(format!("{}: {e}", on.display())) } }
        wrong
    }

    /// Before the disk is let go of.
    pub fn detach() { for (_, on) in now() { let _ = release(&on); } }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_images_in_the_own_folder_of_a_known_package() {
        assert_eq!(place("nyepok", "usr/lib/nyepok/engine.squashfs"), Some("/usr/lib/nyepok/engine".into()));
        for (p, f) in [("other", "usr/lib/other/a.squashfs"), ("nyepok", "usr/lib/other/a.squashfs"), ("nyepok", "usr/lib/nyepok2/a.squashfs"), ("nyepok", "usr/lib/nyepok/a/b.squashfs"),
            ("nyepok", "usr/lib/nyepok/.squashfs"), ("nyepok", "usr/lib/nyepok/...squashfs"), ("nyepok", "usr/lib/nyepok/engine"), ("nyepok", "opt/nyepok/a.squashfs")] { assert_eq!(place(p, f), None, "{p} {f}") }
    }

    #[test]
    fn a_link_only_names_a_file_in_the_own_folder() {
        for d in ["/data/packages", "/run/packages"] { assert_eq!(kept("nyepok", &Path::new(d).join("nyepok.d/3")), Some("nyepok.d/3".into())) }
        for l in ["/data/packages/other.d/0", "/data/packages/nyepok.d/..", "/data/packages/nyepok.d/x/0", "/etc/shadow", "0", "/"] { assert_eq!(kept("nyepok", Path::new(l)), None, "{l}") }
    }

    #[test]
    fn finds_what_is_mounted() {
        let info = "22 1 0:20 / /proc rw - proc proc rw\n40 1 7:0 / /usr/lib/nyepok/engine ro,nosuid,nodev - squashfs /dev/loop0 ro,errors=continue\n41 1 7:1 / /mnt ro shared:3 - squashfs /dev/loop1 ro\n42 1 254:2 / /data rw - ext4 /dev/vda2 rw\n";
        assert_eq!(mounted(info), [("7:0".to_string(), PathBuf::from("/usr/lib/nyepok/engine"))]);
    }
}
