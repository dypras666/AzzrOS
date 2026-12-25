// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! Lets Windows and macOS open the shared folder. The kernel's ksmbd does the work; it asks this program
//! over a generic netlink socket who may sign in and what is shared.
use crate::{record, session, smb};
use accounts::User;
use desktop::sharing::{Sharing, FILES_STATUS, FOLDER};
use net::rpc::{Pipe, Share, DISK, PIPE};
use std::collections::HashMap;
use std::fs;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::time::Duration;

const STARTING_UP: u8 = 2;
const LOGIN: u8 = 4;
const SHARE_CONFIG: u8 = 6;
const TREE_CONNECT: u8 = 8;
const LOGOUT: u8 = 11;
const RPC: u8 = 12;
const SPNEGO: u8 = 14;
const LOGIN_EXT: u8 = 16;

fn put(b: &mut [u8], at: usize, v: &[u8]) { b[at..at + v.len()].copy_from_slice(v) }
fn text(b: &[u8]) -> String { String::from_utf8_lossy(b.split(|c| *c == 0).next().unwrap_or(&[])).into_owned() }
fn u32_at(b: &[u8], i: usize) -> Option<u32> { Some(u32::from_ne_bytes(b.get(i..i + 4)?.try_into().ok()?)) }

struct Netlink { fd: OwnedFd, family: u16, seq: u32 }
impl Netlink {
    fn open() -> io::Result<Self> {
        let fd = unsafe { libc::socket(libc::AF_NETLINK, libc::SOCK_RAW | libc::SOCK_CLOEXEC, libc::NETLINK_GENERIC) };
        if fd < 0 { return Err(io::Error::last_os_error()) }
        let fd = unsafe { OwnedFd::from_raw_fd(fd) };
        let mut a: libc::sockaddr_nl = unsafe { std::mem::zeroed() };
        a.nl_family = libc::AF_NETLINK as _;
        if unsafe { libc::bind(fd.as_raw_fd(), (&a as *const libc::sockaddr_nl).cast(), size_of_val(&a) as _) } != 0 { return Err(io::Error::last_os_error()) }
        let mut n = Netlink { fd, family: libc::GENL_ID_CTRL as u16, seq: 0 };
        // Ask the controller for the number behind the name.
        n.send(3, 2, b"SMBD_GENL\0", libc::NLM_F_REQUEST as u16)?;
        let mut buf = [0; 8192];
        let (kind, body) = n.receive(&mut buf, 2000)?.ok_or(io::ErrorKind::TimedOut)?;
        if kind != libc::GENL_ID_CTRL as u16 { return Err(io::Error::new(io::ErrorKind::NotFound, "the kernel has no file server")) }
        n.family = attributes(&body[4..]).find(|(id, _)| *id == 1).and_then(|(_, v)| Some(u16::from_ne_bytes(v.try_into().ok()?))).ok_or(io::ErrorKind::InvalidData)?;
        Ok(n)
    }
    fn send(&mut self, command: u8, attribute: u16, data: &[u8], flags: u16) -> io::Result<()> {
        self.seq += 1;
        let len = 24 + data.len();
        let mut m = (len as u32).to_ne_bytes().to_vec();
        m.extend(self.family.to_ne_bytes());
        m.extend(flags.to_ne_bytes());
        m.extend(self.seq.to_ne_bytes());
        m.extend([0; 4]);
        m.extend([command, 1, 0, 0]);
        m.extend((4 + data.len() as u16).to_ne_bytes());
        m.extend(attribute.to_ne_bytes());
        m.extend(data);
        while m.len() % 4 != 0 { m.push(0) }
        let total = m.len() as u32;
        put(&mut m, 0, &total.to_ne_bytes());
        if unsafe { libc::send(self.fd.as_raw_fd(), m.as_ptr().cast(), m.len(), 0) } < 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
    }
    /// The next message's type and contents, or nothing if none comes in time.
    fn receive<'a>(&self, buf: &'a mut [u8], wait: i32) -> io::Result<Option<(u16, &'a [u8])>> {
        let mut p = libc::pollfd { fd: self.fd.as_raw_fd(), events: libc::POLLIN, revents: 0 };
        if unsafe { libc::poll(&mut p, 1, wait) } <= 0 { return Ok(None) }
        let mut from: libc::sockaddr_nl = unsafe { std::mem::zeroed() };
        let mut size = size_of_val(&from) as libc::socklen_t;
        let n = unsafe { libc::recvfrom(self.fd.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len(), 0, (&mut from as *mut libc::sockaddr_nl).cast(), &mut size) };
        if n < 0 { return Err(io::Error::last_os_error()) }
        // Only the kernel (port 0) has any business asking for password hashes.
        if n < 20 || from.nl_pid != 0 { return Ok(None) }
        let end = (u32_at(buf, 0).unwrap_or(0) as usize).clamp(16, n as usize);
        Ok(Some((u16::from_ne_bytes([buf[4], buf[5]]), &buf[16..end])))
    }
}
fn attributes(mut b: &[u8]) -> impl Iterator<Item = (u16, &[u8])> {
    std::iter::from_fn(move || {
        let n = u16::from_ne_bytes([*b.first()?, *b.get(1)?]) as usize;
        let id = u16::from_ne_bytes([*b.get(2)?, *b.get(3)?]) & 0x3fff;
        let v = b.get(4..n)?;
        b = b.get(n.next_multiple_of(4)..).unwrap_or(&[]);
        Some((id, v))
    })
}

/// Who it can have been. The kernel does not say: it has a place for the address in its questions, but never fills it in.
fn visitors() -> String {
    let all: Vec<String> = ["tcp", "tcp6"].iter().flat_map(|t| net::connected(&fs::read_to_string(format!("/proc/net/{t}")).unwrap_or_default(), 445)).map(|a| a.to_string()).collect();
    if all.is_empty() { "(network)".into() } else { all.join(" or ") }
}

const CONTROL: &str = "/sys/class/ksmbd-control";
fn state() -> String { fs::read_to_string(format!("{CONTROL}/stats")).unwrap_or_default().split(' ').nth(1).unwrap_or("").to_string() }
/// Closes every connection and makes the kernel server forget what it was told.
pub fn stop() {
    if matches!(state().as_str(), "" | "startup") { return }
    let _ = fs::write(format!("{CONTROL}/kill_server"), "hard");
    for _ in 0..50 { if state() == "startup" { break } std::thread::sleep(Duration::from_millis(100)) }
}

fn start(n: &mut Netlink) -> Result<(), String> {
    let mut b = vec![0u8; 744];
    let signing_required = 3i32;
    put(&mut b, 4, &signing_required.to_ne_bytes());
    put(&mut b, 8, b"SMB2_10");
    put(&mut b, 24, b"SMB3_11");
    put(&mut b, 40, b"SIGEROS");
    put(&mut b, 56, b"WORKGROUP");
    put(&mut b, 120, b"SigerOS");
    put(&mut b, 184, &445u16.to_ne_bytes());
    let most_files = 1024u32;
    put(&mut b, 192, &most_files.to_ne_bytes());
    let id: [u8; 12] = std::fs::read("/etc/machine-id").ok().and_then(|v| v.get(..12)?.try_into().ok()).unwrap_or(*b"SigerOS-disk");
    put(&mut b, 212, &id);
    put(&mut b, 232, &64u32.to_ne_bytes());
    n.send(STARTING_UP, STARTING_UP as u16, &b, (libc::NLM_F_REQUEST | libc::NLM_F_ACK) as u16).map_err(|e| e.to_string())?;
    let mut buf = [0; 8192];
    loop {
        let (kind, body) = n.receive(&mut buf, 3000).map_err(|e| e.to_string())?.ok_or("the kernel did not answer")?;
        if kind != libc::NLMSG_ERROR as u16 { continue }
        match u32_at(body, 0).unwrap_or(0) as i32 { 0 => break, e => return Err(io::Error::from_raw_os_error(-e).to_string()) }
    }
    for _ in 0..50 { if state() == "running" { return Ok(()) } std::thread::sleep(Duration::from_millis(100)) }
    Err(format!("the kernel server is in state '{}'", state()))
}

struct Server { user: User, config: Sharing, folder: String, pipes: HashMap<u32, Pipe>, shares: Vec<Share> }
impl Server {
    fn new(user: User, config: Sharing) -> Self {
        let shares = vec![Share { name: FOLDER.into(), kind: DISK, note: "SigerOS".into() }, Share { name: "IPC$".into(), kind: PIPE, note: "IPC".into() }];
        Server { folder: user.home.join(FOLDER).to_string_lossy().into_owned(), user, config, pipes: HashMap::new(), shares }
    }
    fn login(&self, q: &[u8]) -> Option<Vec<u8>> {
        let name = text(q.get(4..52)?);
        // Two bytes of padding follow the hash; the kernel turns down any other size.
        let mut r = vec![0u8; 148];
        put(&mut r, 0, &q[..4]);
        put(&mut r, 12, &q[4..52]);
        const GOOD: u16 = 1;
        const NO_SUCH_USER: u16 = 8;
        if name.eq_ignore_ascii_case(&self.user.name) {
            // Whoever signs in acts with the rights of the user who shares, and no others.
            put(&mut r, 4, &self.user.gid.to_ne_bytes());
            put(&mut r, 8, &self.user.uid.to_ne_bytes());
            put(&mut r, 60, &GOOD.to_ne_bytes());
            put(&mut r, 62, &16u16.to_ne_bytes());
            put(&mut r, 64, &net::ntlm::password_hash(&self.config.files_password));
        } else { put(&mut r, 60, &NO_SUCH_USER.to_ne_bytes()) }
        Some(r)
    }
    fn share_config(&self, q: &[u8]) -> Option<Vec<u8>> {
        const AVAILABLE: u32 = 1; const BROWSABLE: u32 = 2; const WRITABLE: u32 = 4; const OPLOCKS: u32 = 1 << 7; const IS_PIPE: u32 = 1 << 8;
        let name = text(q.get(4..68)?).to_lowercase();
        let mut r = vec![0u8; 536];
        put(&mut r, 0, &q[..4]);
        put(&mut r, 20, &q[4..68]);
        let flags = if name == "ipc$" { AVAILABLE | IS_PIPE } else if name == FOLDER.to_lowercase() { AVAILABLE | BROWSABLE | WRITABLE | OPLOCKS } else { 0 };
        put(&mut r, 4, &flags.to_ne_bytes());
        for (at, v) in [(8, 0o744u16), (10, 0o755), (16, 0xffff), (18, 0xffff)] { put(&mut r, at, &v.to_ne_bytes()) }
        if flags & BROWSABLE != 0 {
            put(&mut r, 528, &(self.folder.len() as u32 + 1).to_ne_bytes());
            r.extend(self.folder.bytes());
            r.push(0);
        }
        Some(r)
    }
    fn rpc(&mut self, q: &[u8]) -> Option<Vec<u8>> {
        const IOCTL: u32 = 1 << 3; const OPEN: u32 = 1 << 4; const WRITE: u32 = 1 << 5; const READ: u32 = 1 << 6; const CLOSE: u32 = 1 << 7;
        const BAD_HANDLE: u32 = 6;
        let (handle, method, size) = (u32_at(q, 0)?, u32_at(q, 4)?, u32_at(q, 8)? as usize);
        let data = q.get(12..12 + size)?;
        let (mut status, mut out) = (0, vec![]);
        if method & OPEN != 0 {
            // Clients close their pipes; one that does not should not fill the memory.
            if self.pipes.len() > 256 { self.pipes.clear() }
            self.pipes.insert(handle, Pipe::default());
        } else if method & CLOSE != 0 { self.pipes.remove(&handle); }
        else if let Some(p) = self.pipes.get_mut(&handle) {
            if method & (IOCTL | WRITE) != 0 { p.ask(data, "SIGEROS", &self.shares) }
            if method & (IOCTL | READ) != 0 { out = std::mem::take(&mut p.answer) }
        } else { status = BAD_HANDLE }
        let mut r = handle.to_ne_bytes().to_vec();
        r.extend(u32::to_ne_bytes(status));
        r.extend((out.len() as u32).to_ne_bytes());
        r.extend(out);
        Some(r)
    }
    /// The answer to one question from the kernel, or nothing for a mere notice.
    fn answer(&mut self, event: u8, q: &[u8]) -> Option<Vec<u8>> {
        match event {
            LOGIN => self.login(q),
            LOGIN_EXT => { let mut r = vec![0; 136]; put(&mut r, 0, q.get(..4)?); Some(r) }
            SHARE_CONFIG => self.share_config(q),
            TREE_CONNECT => {
                const NO_USER: u16 = 3; const NO_SHARE: u16 = 2; const MAY_WRITE: u16 = 4;
                let (user, share) = (text(q.get(24..72)?), text(q.get(72..136)?).to_lowercase());
                let status = if !user.eq_ignore_ascii_case(&self.user.name) { NO_USER } else if share == "ipc$" || share == FOLDER.to_lowercase() { 0 } else { NO_SHARE };
                if status == 0 && share != "ipc$" {
                    record::login(&visitors(), &format!("opened the shared folder of {}", self.user.name));
                }
                let mut r = vec![0; 72];
                put(&mut r, 0, &q[..4]);
                put(&mut r, 4, &status.to_ne_bytes());
                put(&mut r, 6, &MAY_WRITE.to_ne_bytes());
                Some(r)
            }
            // The kernel looks at the password itself, and only says here that it was wrong.
            LOGOUT => {
                const BAD_PASSWORD: u32 = 2;
                if u32_at(q, 48)? & BAD_PASSWORD != 0 { record::login(&visitors(), &format!("wrong password for the shared folder of {}", self.user.name)) }
                None
            }
            RPC => self.rpc(q),
            // Kerberos tickets mean nothing here; saying so at once makes the client try a password.
            SPNEGO => { let mut r = vec![0; 156]; put(&mut r, 0, q.get(..4)?); put(&mut r, 64, &8u16.to_ne_bytes()); Some(r) }
            _ => None,
        }
    }
}

fn report(s: &str) { let _ = fs::write(FILES_STATUS, s); }

/// Who is logged in, if they share their folder.
fn wish() -> Option<(User, Sharing)> { session::present().map(|u| { let s = Sharing::of(&u.home); (u, s) }).filter(|(_, s)| s.files) }

pub fn run() -> i32 {
    let mut last_problem = String::new();
    let mut last_user = None;
    loop {
        let user = session::present().map(|u| u.name);
        if let Some(u) = last_user.filter(|u| Some(u) != user.as_ref()) { smb::release(&u) }
        last_user = user;
        let Some((user, config)) = wish() else { report("off"); std::thread::sleep(Duration::from_secs(1)); continue };
        if let Err(e) = serve(user, config) {
            if e != last_problem { eprintln!("smbd: {e}") }
            report(&format!("error {e}"));
            last_problem = e;
            std::thread::sleep(Duration::from_secs(5));
        }
    }
}

/// Runs the server until the settings or the user change.
fn serve(user: User, config: Sharing) -> Result<(), String> {
    smb::load_drivers("ksmbd");
    let mut server = Server::new(user, config);
    // The desktop makes it, with the user's own rights.
    if !std::path::Path::new(&server.folder).is_dir() { return Err(format!("{} is missing", server.folder)) }
    // Something may be left over from an earlier run of this program.
    stop();
    let mut n = Netlink::open().map_err(|e| e.to_string())?;
    start(&mut n)?;
    report("on");
    eprintln!("smbd: sharing {}", server.folder);
    let mut buf = vec![0; 128 << 10];
    let mut checked = std::time::Instant::now();
    loop {
        if let Some((kind, body)) = n.receive(&mut buf, 1000).map_err(|e| e.to_string())? {
            if kind == libc::NLMSG_ERROR as u16 { eprintln!("smbd: the kernel refused an answer: {}", io::Error::from_raw_os_error(-(u32_at(body, 0).unwrap_or(0) as i32))) }
            if kind == n.family {
                let event = body[0];
                let answer = attributes(&body[4..]).find(|(id, _)| *id == event as u16).and_then(|(_, q)| server.answer(event, q));
                if let Some(a) = answer { n.send(event + 1, event as u16 + 1, &a, libc::NLM_F_REQUEST as u16).map_err(|e| e.to_string())? }
            }
        }
        // Also while there is a lot to do: whoever switches this off wants it off.
        if checked.elapsed() < Duration::from_secs(1) { continue }
        checked = std::time::Instant::now();
        let same = wish().is_some_and(|(u, s)| u == server.user && s.files_password == server.config.files_password);
        if !same { stop(); return Ok(()) }
        if state() != "running" { return Err("the kernel server stopped".into()) }
    }
}
