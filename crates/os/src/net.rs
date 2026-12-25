// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! Keeps wired interfaces up and addressed, and the clock right.
use crate::dhcp;
use std::collections::HashMap;
use std::fs;
use std::io;
use std::net::{Ipv4Addr, UdpSocket};
use std::os::fd::{AsRawFd, FromRawFd};
use std::time::{Duration, Instant};

fn ifreq(name: &str) -> libc::ifreq {
    let mut r: libc::ifreq = unsafe { std::mem::zeroed() };
    for (d, s) in r.ifr_name.iter_mut().take(15).zip(name.bytes()) { *d = s as _ }
    r
}
fn sockaddr(ip: Ipv4Addr) -> libc::sockaddr {
    let a = libc::sockaddr_in { sin_family: libc::AF_INET as _, sin_port: 0, sin_addr: libc::in_addr { s_addr: u32::from(ip).to_be() }, sin_zero: [0; 8] };
    unsafe { std::mem::transmute(a) }
}
fn ctl<T>(req: u64, arg: &mut T) -> io::Result<()> {
    let s = UdpSocket::bind("0.0.0.0:0")?;
    if unsafe { libc::ioctl(s.as_raw_fd(), req as _, arg as *mut T) } < 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}
fn up(name: &str) -> io::Result<()> {
    let mut r = ifreq(name);
    ctl(libc::SIOCGIFFLAGS as u64, &mut r)?;
    unsafe { r.ifr_ifru.ifru_flags |= libc::IFF_UP as libc::c_short };
    ctl(libc::SIOCSIFFLAGS as u64, &mut r)
}
fn set_addr(name: &str, ip: Ipv4Addr, mask: Option<Ipv4Addr>) -> io::Result<()> {
    let mut r = ifreq(name);
    r.ifr_ifru.ifru_addr = sockaddr(ip);
    ctl(libc::SIOCSIFADDR as u64, &mut r)?;
    if let Some(m) = mask { r.ifr_ifru.ifru_netmask = sockaddr(m); ctl(libc::SIOCSIFNETMASK as u64, &mut r)? }
    Ok(())
}
fn default_route(name: &str, via: Ipv4Addr) -> io::Result<()> {
    let mut dev = std::ffi::CString::new(name)?.into_bytes_with_nul();
    let mut r: libc::rtentry = unsafe { std::mem::zeroed() };
    r.rt_dst = sockaddr(Ipv4Addr::UNSPECIFIED);
    r.rt_genmask = sockaddr(Ipv4Addr::UNSPECIFIED);
    r.rt_gateway = sockaddr(via);
    r.rt_flags = 3; // up, gateway
    r.rt_dev = dev.as_mut_ptr().cast();
    match ctl(libc::SIOCADDRT as u64, &mut r) { Err(e) if e.raw_os_error() == Some(libc::EEXIST) => Ok(()), r => r }
}
fn random() -> u32 { let mut b = [0u8; 4]; unsafe { libc::getrandom(b.as_mut_ptr().cast(), 4, 0) }; u32::from_ne_bytes(b) }

fn socket(name: &str) -> io::Result<UdpSocket> {
    unsafe {
        let fd = libc::socket(libc::AF_INET, libc::SOCK_DGRAM | libc::SOCK_CLOEXEC, 0);
        if fd < 0 { return Err(io::Error::last_os_error()) }
        let s = UdpSocket::from_raw_fd(fd);
        let one = 1i32;
        for o in [libc::SO_REUSEADDR, libc::SO_BROADCAST] { libc::setsockopt(fd, libc::SOL_SOCKET, o, (&one as *const i32).cast(), 4); }
        if libc::setsockopt(fd, libc::SOL_SOCKET, libc::SO_BINDTODEVICE, name.as_ptr().cast(), name.len() as _) < 0 { return Err(io::Error::last_os_error()) }
        let mut a: libc::sockaddr_in = std::mem::zeroed();
        a.sin_family = libc::AF_INET as _;
        a.sin_port = 68u16.to_be();
        if libc::bind(fd, (&a as *const libc::sockaddr_in).cast(), size_of_val(&a) as _) < 0 { return Err(io::Error::last_os_error()) }
        Ok(s)
    }
}

fn negotiate(name: &str) -> io::Result<dhcp::Lease> {
    let mac = fs::read_to_string(format!("/sys/class/net/{name}/address"))?;
    let v: Vec<u8> = mac.trim().split(':').filter_map(|b| u8::from_str_radix(b, 16).ok()).collect();
    let mac: [u8; 6] = v.try_into().map_err(|_| io::Error::other("odd hardware address"))?;
    let (s, xid) = (socket(name)?, random());
    let ask = |kind: u8, want: Option<&dhcp::Lease>, answers: &[u8]| -> io::Result<dhcp::Lease> {
        let mut buf = [0u8; 1500];
        for wait in [1, 2, 4] {
            s.send_to(&dhcp::build(kind, xid, mac, want), "255.255.255.255:67")?;
            let end = Instant::now() + Duration::from_secs(wait);
            while let Some(left) = end.checked_duration_since(Instant::now()).filter(|d| !d.is_zero()) {
                s.set_read_timeout(Some(left))?;
                let Ok(n) = s.recv(&mut buf) else { break };
                if let Some(l) = dhcp::parse(&buf[..n], xid, mac).filter(|l| answers.contains(&l.kind)) { return Ok(l) }
            }
        }
        Err(io::Error::new(io::ErrorKind::TimedOut, "no DHCP server answered"))
    };
    let offer = ask(1, None, &[2])?;
    let l = ask(3, Some(&offer), &[5, 6])?;
    if l.kind == 6 { return Err(io::Error::other("the DHCP server refused")) }
    Ok(l)
}

/// Seconds since 1970 from an NTP server.
fn ntp(host: &str) -> io::Result<i64> {
    let s = UdpSocket::bind("0.0.0.0:0")?;
    s.set_read_timeout(Some(Duration::from_secs(3)))?;
    s.connect((host, 123))?;
    let mut q = [0u8; 48];
    q[0] = 0x23;
    let id = [random().to_ne_bytes(), random().to_ne_bytes()].concat();
    q[40..].copy_from_slice(&id);
    s.send(&q)?;
    let mut r = [0u8; 48];
    // The server echoes our random stamp, so a stranger cannot easily answer for it.
    if s.recv(&mut r)? < 48 || r[0] & 7 != 4 || !(1..16).contains(&r[1]) || r[24..32] != id[..] { return Err(io::Error::other("bad answer")) }
    let t = u32::from_be_bytes([r[40], r[41], r[42], r[43]]) as i64;
    Ok(t - 2_208_988_800 + if t < 0x8000_0000 { 1 << 32 } else { 0 })
}

pub fn run() -> i32 {
    let _ = up("lo");
    let mut renew: HashMap<String, Instant> = HashMap::new();
    let mut retry: HashMap<String, Instant> = HashMap::new();
    let mut clock = Instant::now();
    loop {
        for e in fs::read_dir("/sys/class/net").into_iter().flatten().flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            let read = |f: &str| fs::read_to_string(e.path().join(f)).unwrap_or_default().trim().to_string();
            // Wired only; a wireless interface would first need to join a network.
            if n == "lo" || read("type") != "1" || e.path().join("wireless").exists() || e.path().join("phy80211").exists() { continue }
            let _ = up(&n);
            if read("carrier") != "1" { if renew.remove(&n).is_some() { let _ = set_addr(&n, Ipv4Addr::UNSPECIFIED, None); } continue }
            let now = Instant::now();
            if renew.get(&n).is_some_and(|t| now < *t) || retry.get(&n).is_some_and(|t| now < *t) { continue }
            let done = negotiate(&n).and_then(|l| {
                set_addr(&n, l.ip, Some(l.mask))?;
                if let Some(r) = l.router { default_route(&n, r)? }
                fs::write("/etc/resolv.conf", l.dns.iter().map(|d| format!("nameserver {d}\n")).collect::<String>())?;
                Ok(l)
            });
            match done {
                Ok(l) => { eprintln!("net: {n} has {}", l.ip); renew.insert(n, now + Duration::from_secs((l.secs / 2).max(60) as u64)); clock = now }
                Err(e) => { eprintln!("net: {n}: {e}"); retry.insert(n, now + Duration::from_secs(15)); }
            }
        }
        if !renew.is_empty() && Instant::now() >= clock {
            clock = Instant::now() + match ntp("pool.ntp.org") {
                Ok(t) => { let ts = libc::timespec { tv_sec: t as _, tv_nsec: 0 }; unsafe { libc::clock_settime(libc::CLOCK_REALTIME, &ts) }; Duration::from_secs(6 * 3600) }
                Err(_) => Duration::from_secs(60),
            };
        }
        std::thread::sleep(Duration::from_secs(2));
    }
}
