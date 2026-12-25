// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! The desktop's picture in shared memory, for the program that shows this screen to other computers.
//! The desktop only copies its picture there while somebody is watching.
use crate::gfx::{rect, Canvas, Rect};
use std::fs::OpenOptions;
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::sync::atomic::{AtomicU32, Ordering::*};

const HEAD: usize = 64;
/// The file takes up memory only where something was written.
const MOST: usize = 16 << 20;
const LEN: usize = HEAD + MOST * 4;

#[repr(C)]
struct Head { size: AtomicU32, version: AtomicU32, viewers: AtomicU32 }
pub struct Mirror { at: *mut u8, id: u64 }
// Everything behind the pointer is only touched through atomics.
unsafe impl Send for Mirror {}
unsafe impl Sync for Mirror {}
impl Drop for Mirror { fn drop(&mut self) { unsafe { libc::munmap(self.at.cast(), LEN); } } }

impl Mirror {
    /// A new one that only this user and root can look into. An old one is replaced rather than used again,
    /// because whoever had it before may still have it open.
    pub fn create(path: &str, uid: u32) -> io::Result<Mirror> {
        let _ = std::fs::remove_file(path);
        let f = OpenOptions::new().write(true).create_new(true).mode(0o600).open(path)?;
        f.set_len(LEN as u64)?;
        std::os::unix::fs::fchown(&f, Some(uid), None)?;
        Self::open(path)
    }
    pub fn open(path: &str) -> io::Result<Mirror> {
        let f = OpenOptions::new().read(true).write(true).open(path)?;
        let m = f.metadata()?;
        if m.len() != LEN as u64 { return Err(io::ErrorKind::InvalidData.into()) }
        let p = unsafe { libc::mmap(std::ptr::null_mut(), LEN, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_SHARED, f.as_raw_fd(), 0) };
        if p == libc::MAP_FAILED { Err(io::Error::last_os_error()) } else { Ok(Mirror { at: p.cast(), id: m.ino() }) }
    }
    /// Whether this is still the one that is in use.
    pub fn is_current(&self, path: &str) -> bool { std::fs::metadata(path).is_ok_and(|m| m.ino() == self.id) }
    fn head(&self) -> &Head { unsafe { &*self.at.cast() } }
    fn pixels(&self) -> &[AtomicU32] { unsafe { std::slice::from_raw_parts(self.at.add(HEAD).cast(), MOST) } }
    /// Goes up whenever the picture changes.
    pub fn version(&self) -> u32 { self.head().version.load(Acquire) }
    pub fn viewers(&self) -> u32 { self.head().viewers.load(Acquire) }
    pub fn set_viewers(&self, n: u32) { self.head().viewers.store(n, Release) }
    pub fn size(&self) -> (usize, usize) { let s = self.head().size.load(Acquire); ((s >> 16) as usize, (s & 0xffff) as usize) }

    pub fn publish(&self, f: &Canvas, r: Rect) {
        let (w, h) = (f.w as usize, f.h as usize);
        if w * h > MOST || w > 0xffff || h > 0xffff { return }
        self.head().size.store((w << 16 | h) as u32, Release);
        let r = r.intersect(&rect(0, 0, f.w, f.h));
        for y in r.y..r.bottom() {
            let (a, b) = ((y * f.w + r.x) as usize, (y * f.w + r.right()) as usize);
            for (to, p) in self.pixels()[a..b].iter().zip(&f.px[a..b]) { to.store(*p, Relaxed) }
        }
        self.head().version.fetch_add(1, AcqRel);
    }
    /// Copies the picture out. It may be caught in the middle of a change; then the version goes up again.
    pub fn read(&self, out: &mut Vec<u32>) -> (usize, usize) {
        let (w, h) = self.size();
        let n = (w * h).min(MOST);
        out.clear();
        out.extend(self.pixels()[..n].iter().map(|p| p.load(Relaxed)));
        if n < w * h { (0, 0) } else { (w, h) }
    }
    /// Nobody is watching any more: do not leave the picture lying around.
    pub fn forget(&self) {
        let (w, h) = self.size();
        self.head().size.store(0, Release);
        for p in &self.pixels()[..(w * h).min(MOST)] { p.store(0, Relaxed) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn both_sides_see_the_same_picture() {
        let path = std::env::temp_dir().join(format!("sigeros-mirror-{}", std::process::id()));
        let path = path.to_str().unwrap();
        let (a, b) = (Mirror::create(path, unsafe { libc::getuid() }).unwrap(), Mirror::open(path).unwrap());
        let mut c = Canvas::new(5, 3);
        c.fill(rect(1, 1, 2, 1), 0xff123456);
        let before = b.version();
        a.publish(&c, c.bounds());
        let mut got = vec![];
        assert_eq!((b.read(&mut got), &got, b.version() != before), ((5, 3), &c.px, true));
        a.set_viewers(2);
        assert_eq!(b.viewers(), 2);
        a.forget();
        assert_eq!(b.read(&mut got), (0, 0));
        let c = Mirror::create(path, unsafe { libc::getuid() }).unwrap();
        assert!(c.is_current(path) && !b.is_current(path));
        std::fs::remove_file(path).unwrap();
    }
}
