// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! Finds a computer by name. Home networks rarely have DNS names, so the computers themselves are asked too.
use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, ToSocketAddrs, UdpSocket};
use std::time::{Duration, Instant};

fn question(name: &str) -> Option<Vec<u8>> {
    let mut q = vec![0x4a, 0x7a, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0];
    for l in name.split('.').filter(|l| !l.is_empty()) { if l.len() > 63 { return None } q.push(l.len() as u8); q.extend(l.bytes()) }
    q.extend([0, 0, 1, 0, 1]);
    Some(q)
}
/// Where a name in a packet ends.
fn skip_name(b: &[u8], mut i: usize) -> Option<usize> {
    loop { match *b.get(i)? { 0 => return Some(i + 1), n if n >= 0xc0 => return Some(i + 2), n => i += 1 + n as usize } }
}
fn address(b: &[u8]) -> Option<Ipv4Addr> {
    let count = |i: usize| Some(u16::from_be_bytes([*b.get(i)?, *b.get(i + 1)?]));
    if b.get(2)? & 0x80 == 0 { return None }
    let mut i = 12;
    for _ in 0..count(4)? { i = skip_name(b, i)? + 4 }
    for _ in 0..count(6)? {
        i = skip_name(b, i)?;
        let (kind, len) = (count(i)?, count(i + 8)? as usize);
        if (kind, len) == (1, 4) { return Some(Ipv4Addr::new(*b.get(i + 10)?, *b.get(i + 11)?, *b.get(i + 12)?, *b.get(i + 13)?)) }
        i += 10 + len;
    }
    None
}
/// Asks everyone on the local network: Macs and Linux answer mDNS, Windows answers LLMNR as well.
fn ask_neighbours(name: &str) -> Option<Ipv4Addr> {
    let short = name.strip_suffix(".local").unwrap_or(name);
    if short.contains('.') { return None }
    let s = UdpSocket::bind("0.0.0.0:0").ok()?;
    let mut buf = [0; 1500];
    for _ in 0..3 {
        let _ = s.send_to(&question(&format!("{short}.local"))?, "224.0.0.251:5353");
        let _ = s.send_to(&question(short)?, "224.0.0.252:5355");
        let end = Instant::now() + Duration::from_millis(500);
        while let Some(left) = end.checked_duration_since(Instant::now()).filter(|d| !d.is_zero()) {
            s.set_read_timeout(Some(left)).ok()?;
            let Ok(n) = s.recv(&mut buf) else { break };
            if let Some(a) = address(&buf[..n]) { return Some(a) }
        }
    }
    None
}

/// "name", "name:port" or an address, with the port to use when none is given.
pub fn split_port(host: &str, port: u16) -> (&str, u16) {
    match host.rsplit_once(':') { Some((h, p)) if !h.contains(':') => p.parse().map_or((host, port), |p| (h, p)), _ => (host, port) }
}
pub fn lookup(host: &str, port: u16) -> io::Result<SocketAddr> {
    if let Ok(ip) = host.trim_matches(['[', ']']).parse::<IpAddr>() { return Ok((ip, port).into()) }
    let by_dns = || (host, port).to_socket_addrs().ok().and_then(|a| { let mut a: Vec<_> = a.collect(); a.sort_by_key(|x| !x.is_ipv4()); a.into_iter().next() });
    let near = || ask_neighbours(host).map(|ip| (ip, port).into());
    let found = if host.contains('.') && !host.ends_with(".local") { by_dns() } else { near().or_else(by_dns) };
    found.ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, format!("no computer called {host} was found")))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn answers_and_ports() {
        let mut a = question("mac.local").unwrap();
        a[2] = 0x84;
        a[7] = 1;
        a.extend(b"\xc0\x0c\0\x01\0\x01\0\0\0\x78\0\x04\xc0\xa8\x01\x09");
        assert_eq!(address(&a), Some(Ipv4Addr::new(192, 168, 1, 9)));
        for n in 0..a.len() { address(&a[..n]); }
        assert_eq!(split_port("10.0.2.2:4450", 445), ("10.0.2.2", 4450));
        assert_eq!(split_port("pc", 445), ("pc", 445));
        assert_eq!(split_port("fe80::1", 445), ("fe80::1", 445));
    }
}
