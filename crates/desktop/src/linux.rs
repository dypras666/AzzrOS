// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! Screen output through DRM/KMS (or a plain framebuffer) and input through evdev.
use crate::{app::*, gate::System, gfx::*, icons, keys::{PLAIN, SHIFT}, mirror::Mirror, sharing::PICTURE, splash::Opening, wm::Desktop};
use std::collections::HashSet;
use std::ffi::c_void;
use std::fs::{File, OpenOptions};
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirEntryExt, OpenOptionsExt};
use std::os::unix::net::UnixDatagram;
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};

fn ioctl<T>(f: &File, nr: u32, arg: &mut T) -> io::Result<()> {
    loop {
        if unsafe { libc::ioctl(f.as_raw_fd(), nr as _, arg as *mut T) } >= 0 { return Ok(()) }
        let e = io::Error::last_os_error();
        if e.kind() != io::ErrorKind::Interrupted { return Err(e) }
    }
}
const fn drm<T>(nr: u32) -> u32 { 3 << 30 | (size_of::<T>() as u32) << 16 | 0x64 << 8 | nr }

#[repr(C)] #[derive(Default)]
struct Res { fbs: u64, crtcs: u64, conns: u64, encs: u64, n_fbs: u32, n_crtcs: u32, n_conns: u32, n_encs: u32, min_w: u32, max_w: u32, min_h: u32, max_h: u32 }
#[repr(C)] #[derive(Default, Clone, Copy)]
struct Mode { clock: u32, w: u16, hs: u16, he: u16, ht: u16, skew: u16, h: u16, vs: u16, ve: u16, vt: u16, scan: u16, refresh: u32, flags: u32, kind: u32, name: [u8; 32] }
#[repr(C)] #[derive(Default)]
struct Conn { encs: u64, modes: u64, props: u64, vals: u64, n_modes: u32, n_props: u32, n_encs: u32, enc: u32, id: u32, kind: u32, kind_id: u32, state: u32, mm_w: u32, mm_h: u32, sub: u32, pad: u32 }
#[repr(C)] #[derive(Default)]
struct Enc { id: u32, kind: u32, crtc: u32, crtcs: u32, clones: u32 }
#[repr(C)] #[derive(Default)]
struct Crtc { conns: u64, n_conns: u32, id: u32, fb: u32, x: u32, y: u32, gamma: u32, valid: u32, mode: Mode }
#[repr(C)] #[derive(Default)]
struct Dumb { h: u32, w: u32, bpp: u32, flags: u32, handle: u32, pitch: u32, size: u64 }
#[repr(C)] #[derive(Default)]
struct MapDumb { handle: u32, pad: u32, offset: u64 }
#[repr(C)] #[derive(Default)]
struct Fb { id: u32, w: u32, h: u32, pitch: u32, bpp: u32, depth: u32, handle: u32 }
#[repr(C)] #[derive(Default)]
struct Dirty { fb: u32, flags: u32, color: u32, n: u32, clips: u64 }

struct Screen { w: i32, h: i32, stride: usize, mem: *mut u32, len: usize, dev: File, fb: Option<u32>, handle: u32, crtc: u32, mode: Mode, conn: u32, virt: bool, native: (u16, u16) }

impl Drop for Screen {
    fn drop(&mut self) {
        unsafe { libc::munmap(self.mem.cast(), self.len) };
        if let Some(mut fb) = self.fb {
            let _ = ioctl(&self.dev, drm::<u32>(0xAF), &mut fb);
            let _ = ioctl(&self.dev, drm::<u32>(0xB4), &mut self.handle);
        }
    }
}

/// The connector's state and the modes it offers.
fn connector(dev: &File, id: u32) -> io::Result<(Conn, Vec<Mode>, Vec<u32>)> {
    let mut c = Conn { id, ..Default::default() };
    ioctl(dev, drm::<Conn>(0xA7), &mut c)?;
    let (mut modes, mut encs) = (vec![Mode::default(); c.n_modes as usize], vec![0u32; c.n_encs as usize]);
    let mut c = Conn { id, modes: modes.as_mut_ptr() as u64, encs: encs.as_mut_ptr() as u64, n_modes: c.n_modes, n_encs: c.n_encs, ..Default::default() };
    ioctl(dev, drm::<Conn>(0xA7), &mut c)?;
    modes.truncate(c.n_modes as usize);
    Ok((c, modes, encs))
}

/// A virtual screen shows any size, so halve one that is too fine to read instead of changing its shape.
fn halved(m: &Mode) -> Mode {
    let mut n = *m;
    let mut k = 1;
    while m.w / k > 1920 || m.h / k > 1200 { k += 1 }
    (n.w, n.h) = (m.w / k & !7, m.h / k & !1);
    (n.hs, n.he, n.ht) = (n.w + 8, n.w + 16, n.w + 32);
    (n.vs, n.ve, n.vt) = (n.h + 2, n.h + 4, n.h + 8);
    n.clock = n.ht as u32 * n.vt as u32 * 60 / 1000;
    n.kind = 0;
    n
}

fn map(f: &File, len: usize, off: i64) -> io::Result<*mut u32> {
    let p = unsafe { libc::mmap(std::ptr::null_mut(), len, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_SHARED, f.as_raw_fd(), off as _) };
    if p == libc::MAP_FAILED { Err(io::Error::last_os_error()) } else { Ok(p.cast()) }
}

impl Screen {
    fn drm(path: &str) -> io::Result<Screen> {
        Screen::on(OpenOptions::new().read(true).write(true).custom_flags(libc::O_CLOEXEC).open(path)?)
    }

    fn on(dev: File) -> io::Result<Screen> {
        let none = |s: &str| io::Error::new(io::ErrorKind::NotFound, s.to_string());
        let mut r = Res::default();
        ioctl(&dev, drm::<Res>(0xA0), &mut r)?;
        let (mut crtcs, mut conns) = (vec![0u32; r.n_crtcs as usize], vec![0u32; r.n_conns as usize]);
        let mut r = Res { crtcs: crtcs.as_mut_ptr() as u64, conns: conns.as_mut_ptr() as u64, n_crtcs: r.n_crtcs, n_conns: r.n_conns, ..Default::default() };
        ioctl(&dev, drm::<Res>(0xA0), &mut r)?;
        for id in conns {
            let (c, modes, encs) = connector(&dev, id)?;
            if c.state != 1 || modes.is_empty() { continue }
            let virt = c.kind == 15;
            let own = modes.iter().find(|m| m.kind & 8 != 0).copied();
            // The panel's own mode, unless it is so large that text drawn 1:1 would be tiny.
            let fits = |m: &&Mode| m.w <= 1920 && m.h <= 1200;
            let shrunk = own.filter(|m| virt && !fits(&m)).map(|m| halved(&m));
            let mode = shrunk.or_else(|| modes.iter().filter(fits).find(|m| m.kind & 8 != 0).or_else(|| modes.iter().filter(fits).max_by_key(|m| (m.w as u32 * m.h as u32, m.refresh))).or(modes.first()).copied());
            let Some(mode) = mode else { continue };
            let mut crtc = None;
            for e in encs {
                let mut enc = Enc { id: e, ..Default::default() };
                if ioctl(&dev, drm::<Enc>(0xA6), &mut enc).is_err() { continue }
                crtc = crtcs.iter().enumerate().find(|(i, _)| enc.crtcs >> i & 1 == 1).map(|(_, c)| *c);
                if crtc.is_some() { break }
            }
            let crtc = crtc.ok_or_else(|| none("no usable crtc"))?;
            let (w, h) = (mode.w as u32, mode.h as u32);
            let mut d = Dumb { w, h, bpp: 32, ..Default::default() };
            ioctl(&dev, drm::<Dumb>(0xB2), &mut d)?;
            let mut fb = Fb { w, h, pitch: d.pitch, bpp: 32, depth: 24, handle: d.handle, ..Default::default() };
            ioctl(&dev, drm::<Fb>(0xAE), &mut fb)?;
            let mut m = MapDumb { handle: d.handle, ..Default::default() };
            ioctl(&dev, drm::<MapDumb>(0xB3), &mut m)?;
            let mem = map(&dev, d.size as usize, m.offset as i64)?;
            let s = Screen { w: w as i32, h: h as i32, stride: d.pitch as usize / 4, mem, len: d.size as usize, dev, fb: Some(fb.id), handle: d.handle, crtc, mode, conn: id, virt, native: own.map_or((0, 0), |m| (m.w, m.h)) };
            s.power(true)?;
            return Ok(s);
        }
        Err(none("no display is connected"))
    }

    /// The firmware's framebuffer, for boards whose display has no driver here.
    fn fbdev() -> io::Result<Screen> {
        let dev = OpenOptions::new().read(true).write(true).custom_flags(libc::O_CLOEXEC).open("/dev/fb0")?;
        let mut var = [0u32; 40]; // fb_var_screeninfo
        ioctl(&dev, 0x4600, &mut var)?;
        let mut fix = [0u8; 80]; // fb_fix_screeninfo (64-bit layout)
        ioctl(&dev, 0x4602, &mut fix)?;
        let u = |o: usize| u32::from_ne_bytes([fix[o], fix[o + 1], fix[o + 2], fix[o + 3]]);
        let (w, h, bpp, len, line) = (var[0], var[1], var[6], u(24), u(48));
        if bpp != 32 || w == 0 || line < w * 4 || (len as u64) < line as u64 * h as u64 { return Err(io::Error::new(io::ErrorKind::Unsupported, format!("framebuffer {w}x{h} at {bpp} bpp"))) }
        Ok(Screen { w: w as i32, h: h as i32, stride: line as usize / 4, mem: map(&dev, len as usize, 0)?, len: len as usize, dev, fb: None, handle: 0, crtc: 0, mode: Mode::default(), conn: 0, virt: false, native: (0, 0) })
    }

    fn open() -> io::Result<Screen> {
        let mut last = io::Error::new(io::ErrorKind::NotFound, "no display device");
        for i in 0..4 { match Screen::drm(&format!("/dev/dri/card{i}")) { Ok(s) => return Ok(s), Err(e) if e.raw_os_error() == Some(libc::ENOENT) => {} Err(e) => last = e } }
        Err(last)
    }

    /// Show the picture, or stop sending one so that the monitor goes to sleep.
    fn power(&self, on: bool) -> io::Result<()> {
        let Some(fb) = self.fb else { return Ok(()) };
        let mut set = Crtc { id: self.crtc, ..Default::default() };
        if on { set = Crtc { conns: &self.conn as *const u32 as u64, n_conns: 1, fb, valid: 1, mode: self.mode, ..set } }
        ioctl(&self.dev, drm::<Crtc>(0xA2), &mut set)
    }

    /// A new screen if the virtual machine's window has changed size. Real monitors are not asked:
    /// reading their description takes long enough to be seen as a stutter.
    fn changed(&self) -> Option<Screen> {
        if !self.virt { return None }
        let (c, modes, _) = connector(&self.dev, self.conn).ok()?;
        let m = modes.iter().find(|m| m.kind & 8 != 0)?;
        if c.state != 1 || (m.w, m.h) == self.native || m.w < 640 || m.h < 400 { return None }
        Screen::on(self.dev.try_clone().ok()?).map_err(|e| eprintln!("desktop: cannot change to {}x{}: {e}", m.w, m.h)).ok()
    }

    /// Copy part of the frame out, with the pointer drawn over it.
    fn show(&mut self, f: &Canvas, d: Rect, cur: &Canvas, at: (i32, i32)) {
        let d = d.intersect(&rect(0, 0, self.w, self.h));
        if d.is_empty() { return }
        let mut line = vec![0u32; d.w as usize];
        for y in d.y..d.bottom() {
            let s = (y * f.w + d.x) as usize;
            line.copy_from_slice(&f.px[s..s + d.w as usize]);
            if y >= at.1 && y < at.1 + cur.h {
                for x in d.x.max(at.0)..d.right().min(at.0 + cur.w) {
                    let c = cur.px[((y - at.1) * cur.w + x - at.0) as usize];
                    let a = 255 - (c >> 24);
                    if a == 255 { continue }
                    let p = &mut line[(x - d.x) as usize];
                    let ch = |s: u32| ((c >> s & 255) + (*p >> s & 255) * a / 255).min(255) << s;
                    *p = ch(0) | ch(8) | ch(16);
                }
            }
            // In bounds: d lies within w x h, and the mapping holds stride * h pixels.
            unsafe { std::ptr::copy_nonoverlapping(line.as_ptr(), self.mem.add(y as usize * self.stride + d.x as usize), d.w as usize) }
        }
        if let Some(fb) = self.fb {
            let clip = [d.x as u16, d.y as u16, d.right() as u16, d.bottom() as u16];
            // Drivers that scan out memory directly do not need this and say so.
            let _ = ioctl(&self.dev, drm::<Dirty>(0xB1), &mut Dirty { fb, n: 1, clips: clip.as_ptr() as u64, ..Default::default() });
        }
    }
}

#[repr(C)] #[derive(Clone, Copy)]
struct InputEvent { sec: i64, usec: i64, kind: u16, code: u16, value: i32 }

struct Device { file: File, x: Option<(i32, i32)>, y: Option<(i32, i32)> }

impl Device {
    fn new(file: File) -> Device {
        let range = |axis: u32| {
            let mut a = [0i32; 6];
            (ioctl(&file, 2 << 30 | 24 << 16 | 0x45 << 8 | (0x40 + axis), &mut a).is_ok() && a[2] > a[1]).then_some((a[1], a[2]))
        };
        let (x, y) = (range(0), range(1));
        // Keep key presses from also reaching the text console behind the desktop.
        unsafe { libc::ioctl(file.as_raw_fd(), (1u32 << 30 | 4 << 16 | 0x45 << 8 | 0x90) as _, 1) };
        Device { file, x, y }
    }
}

/// `inputd`: opens keyboards and mice as they appear and hands them to the desktop through descriptor 0.
/// The desktop cannot do that itself once it runs as the user, who must not be able to read them behind its back.
pub fn inputd() -> io::Result<()> {
    let out = UnixDatagram::from(unsafe { OwnedFd::from_raw_fd(0) });
    let mut known: HashSet<(std::ffi::OsString, u64)> = HashSet::new();
    loop {
        // A device that is plugged in again gets its old name, but another inode.
        let now: HashSet<_> = std::fs::read_dir("/dev/input").into_iter().flatten().flatten().filter(|e| e.file_name().as_bytes().starts_with(b"event")).map(|e| (e.file_name(), e.ino())).collect();
        for k in now.difference(&known).cloned().collect::<Vec<_>>() {
            let Ok(f) = OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC).open(std::path::Path::new("/dev/input").join(&k.0)) else { continue };
            pass(&out, &f)?;
            known.insert(k);
        }
        known.retain(|k| now.contains(k));
        // Until the next look, or until the desktop is gone.
        let mut p = libc::pollfd { fd: 0, events: libc::POLLIN, revents: 0 };
        if unsafe { libc::poll(&mut p, 1, 1000) } > 0 { return Ok(()) }
    }
}

const ROOM: usize = unsafe { libc::CMSG_SPACE(4) } as usize;
#[repr(align(8))] struct Control([u8; ROOM]);

fn message<T>(c: &mut Control, f: impl FnOnce(&mut libc::msghdr) -> T) -> T {
    let mut byte = 0u8;
    let mut part = libc::iovec { iov_base: (&mut byte as *mut u8).cast(), iov_len: 1 };
    let mut m: libc::msghdr = unsafe { std::mem::zeroed() };
    m.msg_iov = &mut part;
    m.msg_iovlen = 1;
    m.msg_control = c.0.as_mut_ptr().cast();
    m.msg_controllen = ROOM as _;
    f(&mut m)
}

fn pass(to: &UnixDatagram, f: &File) -> io::Result<()> {
    message(&mut Control([0; ROOM]), |m| unsafe {
        let h = libc::CMSG_FIRSTHDR(m);
        (*h).cmsg_level = libc::SOL_SOCKET;
        (*h).cmsg_type = libc::SCM_RIGHTS;
        (*h).cmsg_len = libc::CMSG_LEN(4) as _;
        libc::CMSG_DATA(h).cast::<i32>().write_unaligned(f.as_raw_fd());
        if libc::sendmsg(to.as_raw_fd(), m, 0) < 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
    })
}

/// The next device that `inputd` has sent, if there is one.
fn receive(from: &UnixDatagram) -> Option<File> {
    message(&mut Control([0; ROOM]), |m| unsafe {
        if libc::recvmsg(from.as_raw_fd(), m, libc::MSG_DONTWAIT | libc::MSG_CMSG_CLOEXEC) <= 0 { return None }
        let h = libc::CMSG_FIRSTHDR(m);
        (!h.is_null() && (*h).cmsg_type == libc::SCM_RIGHTS).then(|| File::from_raw_fd(libc::CMSG_DATA(h).cast::<i32>().read_unaligned()))
    })
}

pub fn keymap(code: u16, shift: bool, caps: bool, num: bool) -> Option<Key> {
    Some(match code {
        1 => Key::Esc, 14 => Key::Backspace, 15 => Key::Tab, 28 | 96 => Key::Enter,
        59..=68 => Key::F((code - 58) as u8), 87 => Key::F(11), 88 => Key::F(12),
        102 => Key::Home, 103 => Key::Up, 104 => Key::PgUp, 105 => Key::Left, 106 => Key::Right, 107 => Key::End, 108 => Key::Down, 109 => Key::PgDn, 111 => Key::Delete,
        74 => Key::Char('-'), 78 => Key::Char('+'), 98 => Key::Char('/'),
        71..=83 if num => Key::Char(b"789-456+1230."[code as usize - 71] as char),
        71 => Key::Home, 72 => Key::Up, 73 => Key::PgUp, 75 => Key::Left, 77 => Key::Right, 79 => Key::End, 80 => Key::Down, 81 => Key::PgDn, 83 => Key::Delete,
        c if (c as usize) < PLAIN.len() => {
            let p = PLAIN[c as usize];
            if p == 0 { return None }
            Key::Char(if shift != (caps && p.is_ascii_lowercase()) { SHIFT[c as usize] } else { p } as char)
        }
        _ => return None,
    })
}

/// Where the pointer is while there is none.
const AWAY: (i32, i32) = (-99, -99);

/// Run the desktop; returns only if it cannot start. Starts as root, and becomes the user who logs in.
pub fn run(sys: Arc<dyn System>) -> io::Result<()> {
    let t0 = Instant::now();
    let mut screen = loop {
        match Screen::open() {
            Ok(s) => break s,
            // The display driver may still be loading; only then settle for the firmware's picture.
            Err(e) if t0.elapsed() > Duration::from_secs(6) => match Screen::fbdev() { Ok(s) => break s, Err(f) => return Err(io::Error::new(e.kind(), format!("{e}; {f}"))) },
            Err(_) => std::thread::sleep(Duration::from_millis(100)),
        }
    };
    let cur = icons::pointer();
    // Only when the computer has just been switched on: this file goes away with the memory it is in.
    let mut opening = File::create_new("/run/opened").is_ok().then(|| Opening::new(screen.w, screen.h));
    let mut progress = |screen: &mut Screen, done| if let Some(o) = &mut opening { o.progress(done); screen.show(&o.picture, o.picture.bounds(), &cur, AWAY) };
    progress(&mut screen, 0.85);
    let seen = Instant::now();
    let (input, theirs) = UnixDatagram::pair()?;
    Command::new("/bin/amros").arg("inputd").stdin(OwnedFd::from(theirs)).spawn()?;
    let mut d = Desktop::new(screen.w, screen.h, sys.defaults());
    d.on_power = Box::new(|p| match p {
        // Init starts the desktop again, as root and with the login screen.
        Power::Logout => std::process::exit(0),
        p => if let Err(e) = Command::new(if p == Power::Off { "/bin/poweroff" } else { "/bin/reboot" }).spawn() { eprintln!("desktop: {e}") },
    });
    // Only root may take the note away, so before anybody logs in.
    d.news = crate::apps::update::news();
    d.start(sys);
    eprintln!("desktop: {}x{} ready", screen.w, screen.h);
    progress(&mut screen, 1.0);
    if let Some(o) = opening {
        // Long enough to be a picture and not a flash; most of it has passed by now on a slow computer.
        std::thread::sleep(Duration::from_millis(500).saturating_sub(seen.elapsed()));
        d.render();
        let (start, mut between) = (Instant::now(), Canvas::new(screen.w, screen.h));
        loop {
            let t = start.elapsed().as_secs_f32() / 0.3;
            o.fade(&d.frame, t, &mut between);
            let at = if t < 1.0 { AWAY } else { (screen.w / 2 - 1, screen.h / 2 - 1) };
            screen.show(&between, between.bounds(), &cur, at);
            if t >= 1.0 { break }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    let mut devs: Vec<Device> = vec![];
    let (mut mx, mut my) = (screen.w as f32 / 2.0, screen.h as f32 / 2.0);
    let mut shown = (mx as i32, my as i32);
    let mut held: HashSet<u16> = HashSet::new();
    // What each key that is down has typed: by the time it is let go, shift may have changed.
    let mut typed: Vec<(u16, Key)> = vec![];
    let (mut caps, mut num) = (false, true);
    // The key that ended the screen saver, and whether the screen is switched off.
    let (mut woke, mut dark) = (0, false);
    let mut last_frame = Instant::now();
    let mut last_size = Instant::now();
    let (mut mirror, mut watched) = (None::<Mirror>, false);
    loop {
        if last_size.elapsed() > Duration::from_millis(500) && !d.resting() {
            last_size = Instant::now();
            if let Some(s) = screen.changed() {
                mx *= s.w as f32 / screen.w as f32;
                my *= s.h as f32 / screen.h as f32;
                screen = s; // the old picture is released only now that the new one is in place
                d.resize(screen.w, screen.h);
                eprintln!("desktop: {}x{} resized", screen.w, screen.h);
            }
            // Only for the user who chose to share the screen: the login screen, which runs as root, is not shown to anybody.
            if unsafe { libc::geteuid() } != 0 && !mirror.as_ref().is_some_and(|m| m.is_current(PICTURE)) { mirror = Mirror::open(PICTURE).ok(); watched = false }
        }
        while let Some(f) = receive(&input) { devs.push(Device::new(f)) }
        let wins = d.fds();
        let mut fds: Vec<libc::pollfd> = devs.iter().map(|d| d.file.as_raw_fd()).chain([input.as_raw_fd()]).chain(wins.iter().map(|w| w.1)).map(|fd| libc::pollfd { fd, events: libc::POLLIN, revents: 0 }).collect();
        let wait = if d.busy() { 15u64.saturating_sub(last_frame.elapsed().as_millis() as u64) as i32 } else { d.wait() };
        // With the screen saver on it might wait for ever, and a viewer who comes then would not get a picture.
        let wait = if mirror.is_some() && !(0..=500).contains(&wait) { 500 } else { wait };
        unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as _, wait) };

        let mut gone = vec![];
        for (i, dev) in devs.iter().enumerate() {
            if fds[i].revents == 0 { continue }
            let mut buf = [InputEvent { sec: 0, usec: 0, kind: 0, code: 0, value: 0 }; 64];
            loop {
                let n = unsafe { libc::read(dev.file.as_raw_fd(), buf.as_mut_ptr() as *mut c_void, size_of_val(&buf)) };
                if n <= 0 { if n == 0 || io::Error::last_os_error().raw_os_error() == Some(libc::ENODEV) { gone.push(i) } break }
                let (mut dx, mut dy) = (0, 0);
                for e in &buf[..n as usize / size_of::<InputEvent>()] {
                    let scale = |r: Option<(i32, i32)>, size: i32| r.map(|(lo, hi)| (e.value - lo) as f32 / (hi - lo) as f32 * (size - 1) as f32);
                    match (e.kind, e.code) {
                        (0, _) => {
                            // A little acceleration: slow movements stay precise.
                            let k = 1.0 + ((dx as f32).hypot(dy as f32) / 12.0).min(1.6);
                            mx = (mx + dx as f32 * k).clamp(0.0, screen.w as f32 - 1.0);
                            my = (my + dy as f32 * k).clamp(0.0, screen.h as f32 - 1.0);
                            (dx, dy) = (0, 0);
                            d.pointer(mx as i32, my as i32);
                        }
                        (2, 0) => dx += e.value, (2, 1) => dy += e.value, (2, 8) => d.wheel(e.value),
                        (3, 0) => mx = scale(dev.x, screen.w).unwrap_or(mx), (3, 1) => my = scale(dev.y, screen.h).unwrap_or(my),
                        (1, 0x110 | 0x111 | 0x14a) if e.value < 2 => { d.pointer(mx as i32, my as i32); d.button(e.value == 1, e.code == 0x111) }
                        (1, code) if code < 0x100 => {
                            if e.value == 1 { held.insert(code); if d.touch() { woke = code } } else if e.value == 0 { held.remove(&code); }
                            let h = |c: &[u16]| c.iter().any(|c| held.contains(c));
                            let m = Mods { shift: h(&[42, 54]), ctrl: h(&[29, 97]), cmd: h(&[125, 126, 56, 100]) };
                            d.set_mods(m);
                            // It does nothing else, however long it is held.
                            if code == woke { if e.value == 0 { woke = 0 } continue }
                            if code == 58 && e.value == 1 { caps = !caps }
                            if code == 69 && e.value == 1 { num = !num }
                            let raw = d.raw_key(code, e.value > 0);
                            let new = if e.value > 0 && !raw { keymap(code, m.shift, caps, num) } else { None };
                            if let Some(i) = typed.iter().position(|t| t.0 == code && Some(t.1) != new) { d.key_up(typed.remove(i).1) }
                            if let Some(k) = new {
                                if !typed.contains(&(code, k)) { typed.push((code, k)) }
                                d.key(k)
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        for i in gone.into_iter().rev() { devs.remove(i); for k in held.drain() { d.raw_key(k, false); } for t in typed.drain(..) { d.key_up(t.1) } }
        for (w, p) in wins.iter().zip(&fds[fds.len() - wins.len()..]) { if p.revents != 0 { d.readable(w.0) } }
        d.tick();

        let viewers = mirror.as_ref().map_or(0, |m| m.viewers());
        if (viewers > 0) != watched {
            watched = viewers > 0;
            if let Some(m) = &mirror { if watched { d.toast(tr("Layar ini sedang dilihat dari komputer lain.")); m.publish(&d.frame, d.frame.bounds()) } else { m.forget() } }
        }

        // A virtual screen stays on, for its window would only show a message; it is black anyway.
        let off = d.screen_off() && !screen.virt;
        // On again before painting: until then the monitor shows the black that was left there, not what is behind the lock.
        if off != dark { match screen.power(!off) { Ok(()) => dark = off, Err(e) => eprintln!("desktop: cannot switch the screen {}: {e}", if off { "off" } else { "on" }) } }

        let at = if d.resting() { AWAY } else { (mx as i32, my as i32) };
        let whole = |p: (i32, i32)| rect(p.0 - 1, p.1 - 1, cur.w, cur.h);
        if d.busy() && last_frame.elapsed() >= Duration::from_millis(14) {
            last_frame = Instant::now();
            if let Some(r) = d.render() {
                screen.show(&d.frame, r, &cur, (at.0 - 1, at.1 - 1));
                if let Some(m) = mirror.as_ref().filter(|_| watched) { m.publish(&d.frame, r) }
            }
        }
        if at != shown || t0.elapsed() < Duration::from_secs(1) {
            for r in [whole(shown), whole(at)] { screen.show(&d.frame, r, &cur, (at.0 - 1, at.1 - 1)) }
            shown = at;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn abi_sizes() { assert_eq!((size_of::<Mode>(), size_of::<Conn>(), size_of::<Crtc>(), size_of::<Res>(), size_of::<Dumb>(), size_of::<InputEvent>()), (68, 80, 104, 64, 32, 24)) }
    #[test] fn keys() {
        assert_eq!(keymap(30, false, false, true), Some(Key::Char('a')));
        assert_eq!(keymap(30, true, true, true), Some(Key::Char('a')));
        assert_eq!(keymap(2, true, false, true), Some(Key::Char('!')));
        assert_eq!(keymap(57, false, false, true), Some(Key::Char(' ')));
        assert_eq!(keymap(53, true, false, true), Some(Key::Char('?')));
        assert_eq!(keymap(43, true, false, true), Some(Key::Char('|')));
        assert_eq!(keymap(80, false, false, true), Some(Key::Char('2')));
    }
}
