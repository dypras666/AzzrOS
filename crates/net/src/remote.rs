// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! The program behind a window that shows another computer. The desktop starts it with a socket as standard input.
use crate::{rdp, vnc};
use desktop::wire::{Ask, Reason, Start, Tell};
use std::io::{self, Write};
use std::net::TcpStream;
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::net::UnixStream;
use std::time::Duration;

/// Why the connection ended.
pub struct Failure(pub Reason, pub String);
impl From<io::Error> for Failure { fn from(e: io::Error) -> Self { Failure(Reason::Ended, e.to_string()) } }
pub type Res<T> = Result<T, Failure>;
pub fn odd(s: impl Into<String>) -> Failure { Failure(Reason::Other, s.into()) }

/// The desktop's end.
pub struct Link { s: UnixStream, buf: Vec<u8> }
impl Link {
    pub fn new(s: UnixStream) -> Self { Link { s, buf: vec![] } }
    pub fn fd(&self) -> i32 { self.s.as_raw_fd() }
    /// Waits while the desktop is busy, which slows the remote computer down instead of filling the memory.
    pub fn tell(&mut self, t: &Tell) -> io::Result<()> { self.s.write_all(&t.encode()) }
    /// What has come in so far; an error when the window was closed.
    pub fn asked(&mut self) -> io::Result<Vec<Ask>> {
        let mut b = [0u8; 4096];
        loop {
            let n = unsafe { libc::recv(self.fd(), b.as_mut_ptr().cast(), b.len(), libc::MSG_DONTWAIT) };
            if n == 0 { return Err(io::ErrorKind::UnexpectedEof.into()) }
            if n < 0 {
                let e = io::Error::last_os_error();
                if matches!(e.kind(), io::ErrorKind::WouldBlock) { break }
                if e.kind() != io::ErrorKind::Interrupted { return Err(e) }
                continue;
            }
            self.buf.extend(&b[..n as usize]);
        }
        let mut v = vec![];
        while let Some(a) = Ask::take(&mut self.buf).map_err(|_| io::Error::from(io::ErrorKind::InvalidData))? { v.push(a) }
        Ok(v)
    }
}

/// Waits until one of the two has something to read.
pub fn wait(fds: [i32; 2], millis: i32) {
    let mut p = fds.map(|fd| libc::pollfd { fd, events: libc::POLLIN, revents: 0 });
    unsafe { libc::poll(p.as_mut_ptr(), 2, millis) };
}

pub fn connect(host: &str, port: u16) -> Res<TcpStream> {
    let (name, port) = crate::resolve::split_port(host, port);
    let away = |e: io::Error| Failure(Reason::Unreachable, e.to_string());
    let s = TcpStream::connect_timeout(&crate::resolve::lookup(name, port).map_err(away)?, Duration::from_secs(8)).map_err(away)?;
    s.set_nodelay(true)?;
    s.set_read_timeout(Some(Duration::from_secs(20)))?;
    s.set_write_timeout(Some(Duration::from_secs(20)))?;
    // A computer that was switched off never says goodbye.
    let set = |level, name, v: i32| unsafe { libc::setsockopt(s.as_raw_fd(), level, name, (&v as *const i32).cast(), 4) };
    set(libc::SOL_SOCKET, libc::SO_KEEPALIVE, 1);
    #[cfg(target_os = "linux")]
    for (name, v) in [(libc::TCP_KEEPIDLE, 10), (libc::TCP_KEEPINTVL, 5), (libc::TCP_KEEPCNT, 3)] { set(libc::IPPROTO_TCP, name, v); }
    Ok(s)
}

pub fn serve(s: UnixStream) -> i32 {
    let mut link = Link::new(s);
    let start: Start = loop {
        wait([link.fd(), -1], -1);
        match link.asked() { Ok(v) => if let Some(Ask::Start(s)) = v.into_iter().next() { break s }, Err(_) => return 1 }
    };
    let r = if start.windows { rdp::run(&mut link, &start) } else { vnc::run(&mut link, &start) };
    if let Err(Failure(why, text)) = r { let _ = link.tell(&Tell::Failed(why, text)); return 1 }
    0
}
/// Uses the socket that is standard input.
pub fn main() -> i32 { serve(unsafe { UnixStream::from_raw_fd(0) }) }
