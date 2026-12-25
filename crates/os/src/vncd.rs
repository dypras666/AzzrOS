// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! Shows the screen of the user who is logged in, if they want that, to VNC viewers.
//! This part runs as root to get at the input system; the part that talks to the network runs as the user.
use crate::{record, session};
use accounts::User;
use desktop::mirror::Mirror;
use desktop::sharing::{Sharing, PICTURE, SCREEN_STATUS};
use net::vncd::{serve, Seat};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::net::{IpAddr, Ipv6Addr, TcpListener};
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixDatagram;
use std::sync::atomic::{AtomicU32, Ordering::*};
use std::time::Duration;

const PORT: u16 = 5900;
const MOST_VIEWERS: u32 = 8;

/// A keyboard and a pointer that exist only here.
struct Hands(File);
/// One end of the pointer's range; the other is 0.
const FAR: i32 = 65535;
const KEY: u16 = 1; const REL: u16 = 2; const ABS: u16 = 3;
const LEFT: u16 = 0x110; const RIGHT: u16 = 0x111; const MIDDLE: u16 = 0x112;

impl Hands {
    fn new() -> io::Result<Hands> {
        let f = OpenOptions::new().write(true).open("/dev/uinput")?;
        let ask = |nr: u32, size: u32, arg: usize| if unsafe { libc::ioctl(f.as_raw_fd(), ((size > 0) as u32 * (1 << 30) | size << 16 | 0x55 << 8 | nr) as _, arg) } < 0 { Err(io::Error::last_os_error()) } else { Ok(()) };
        for kind in [KEY, REL, ABS] { ask(100, 4, kind as usize)? }
        for k in (1..=127).chain([LEFT, RIGHT, MIDDLE]) { ask(101, 4, k as usize)? }
        ask(102, 4, 8)?;
        for axis in [0u16, 1] {
            ask(103, 4, axis as usize)?;
            let mut a = [0u8; 28];
            a[..2].copy_from_slice(&axis.to_ne_bytes());
            a[12..16].copy_from_slice(&FAR.to_ne_bytes());
            ask(4, 28, a.as_ptr() as usize)?;
        }
        let mut s = [0u8; 92];
        s[0] = 6; // a virtual bus
        s[8..30].copy_from_slice(b"SigerOS remote desktop");
        ask(3, 92, s.as_ptr() as usize)?;
        ask(1, 0, 0)?;
        Ok(Hands(f))
    }
    fn send(&self, events: &[(u16, u16, i32)]) {
        let mut b = vec![];
        for (kind, code, value) in events.iter().chain(&[(0, 0, 0)]) {
            b.extend([0; 16]);
            b.extend(kind.to_ne_bytes());
            b.extend(code.to_ne_bytes());
            b.extend(value.to_ne_bytes());
        }
        if let Err(e) = (&self.0).write_all(&b) { eprintln!("vncd: input: {e}") }
    }
}

struct Room { mirror: Mirror, hands: Hands, viewers: AtomicU32, tell: UnixDatagram }
impl Seat for Room {
    fn version(&self) -> u32 { self.mirror.version() }
    fn picture(&self, out: &mut Vec<u32>) -> (usize, usize) { self.mirror.read(out) }
    // Only root can write to the log, so the other part does it. All it is told is an address, and whether the password was right.
    fn tried(&self, from: IpAddr, right: bool) {
        let a = match from { IpAddr::V4(a) => a.to_ipv6_mapped(), IpAddr::V6(a) => a };
        let mut m = [right as u8; 17];
        m[1..].copy_from_slice(&a.octets());
        let _ = self.tell.send(&m);
    }
    fn viewer(&self, came: bool) {
        let n = if came { self.viewers.fetch_add(1, AcqRel) + 1 } else { self.viewers.fetch_sub(1, AcqRel) - 1 };
        self.mirror.set_viewers(n);
        eprintln!("vncd: {n} watching");
    }
    fn key(&self, code: u16, down: bool) { self.hands.send(&[(KEY, code, down as i32)]) }
    fn pointer(&self, x: usize, y: usize, buttons: u8) {
        let (w, h) = self.mirror.size();
        let mut v = vec![];
        // Rounded up, because the desktop rounds down.
        if x != usize::MAX { for (axis, at, size) in [(0, x, w), (1, y, h)] { if size > 1 { v.push((ABS, axis, (at * FAR as usize).div_ceil(size - 1).min(FAR as usize) as i32)) } } }
        for (i, b) in [LEFT, MIDDLE, RIGHT].into_iter().enumerate() { v.push((KEY, b, (buttons >> i & 1) as i32)) }
        self.hands.send(&v);
    }
    fn wheel(&self, up: bool) { self.hands.send(&[(REL, 8, if up { 1 } else { -1 })]) }
    // The program is stopped as a whole when the user has had enough.
    fn open(&self) -> bool { true }
}

fn report(s: &str) { let _ = fs::write(SCREEN_STATUS, s); }
/// Writes down who has tried to watch the screen since the last time.
fn write_down(heard: &UnixDatagram, whose: &str) {
    let mut m = [0u8; 17];
    // The other part belongs to the user. It must not be able to keep this one busy.
    for _ in 0..20 {
        if !heard.recv(&mut m).is_ok_and(|n| n == m.len()) { break }
        let from = Ipv6Addr::from(<[u8; 16]>::try_from(&m[1..]).unwrap_or_default()).to_canonical().to_string();
        record::login(&from, &format!("{} the shared screen of {whose}", if m[0] == 1 { "watches" } else { "wrong password for" }));
    }
}
fn wish() -> Option<(User, String)> { session::present().map(|u| { let s = Sharing::of(&u.home); (u, s) }).filter(|(_, s)| s.screen).map(|(u, s)| (u, s.screen_password)) }

pub fn run() -> i32 {
    let mut child: Option<(i32, UnixDatagram, (User, String))> = None;
    let mut last_problem = String::new();
    report("off");
    loop {
        let want = wish();
        if let Some((pid, heard, had)) = &child {
            write_down(heard, &had.0.name);
            let ended = unsafe { libc::waitpid(*pid, std::ptr::null_mut(), libc::WNOHANG) } == *pid;
            if ended || want.as_ref() != Some(had) {
                if !ended { unsafe { libc::kill(*pid, libc::SIGKILL); libc::waitpid(*pid, std::ptr::null_mut(), 0); } }
                let _ = fs::remove_file(PICTURE);
                report("off");
                child = None;
            }
        }
        if let (Some(w), None) = (want, &child) {
            match start(&w) {
                Ok((pid, heard)) => { eprintln!("vncd: sharing the screen of {}", w.0.name); report("on"); last_problem.clear(); child = Some((pid, heard, w)) }
                Err(e) => { let e = e.to_string(); report(&format!("error {e}")); if e != last_problem { eprintln!("vncd: {e}"); last_problem = e } }
            }
        }
        std::thread::sleep(Duration::from_secs(1));
    }
}

fn start((user, password): &(User, String)) -> io::Result<(i32, UnixDatagram)> {
    // On both kinds of addresses, if there are both.
    let door = TcpListener::bind(("::", PORT)).or_else(|_| TcpListener::bind(("0.0.0.0", PORT)))?;
    let (heard, tell) = UnixDatagram::pair()?;
    // Neither side waits for the other.
    heard.set_nonblocking(true)?;
    tell.set_nonblocking(true)?;
    let room = Room { hands: Hands::new()?, mirror: Mirror::create(PICTURE, user.uid)?, viewers: AtomicU32::new(0), tell };
    // This program has a single thread, so the copy may go on like any other program.
    let pid = unsafe { libc::fork() };
    if pid < 0 { return Err(io::Error::last_os_error()) }
    if pid > 0 { return Ok((pid, heard)) }
    drop(heard);
    unsafe { libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL) };
    if let Err(e) = session::become_user(user) { eprintln!("vncd: {e}"); std::process::exit(1) }
    // Changing the user undoes the first one.
    unsafe { libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL) };
    let guests = AtomicU32::new(0);
    std::thread::scope(|t| loop {
        let Ok((s, from)) = door.accept() else { std::thread::sleep(Duration::from_millis(200)); continue };
        if guests.fetch_add(1, AcqRel) >= MOST_VIEWERS { guests.fetch_sub(1, AcqRel); continue }
        let (room, guests) = (&room, &guests);
        t.spawn(move || {
            if let Err(e) = serve(s, room, password) { eprintln!("vncd: {}: {e}", from.ip()) }
            guests.fetch_sub(1, AcqRel);
        });
    })
}
