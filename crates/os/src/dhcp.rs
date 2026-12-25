// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! DHCP messages, kept apart from the sockets so they can be tested anywhere.
use std::net::Ipv4Addr;

#[derive(Debug, Clone, PartialEq)]
pub struct Lease { pub kind: u8, pub ip: Ipv4Addr, pub mask: Ipv4Addr, pub router: Option<Ipv4Addr>, pub dns: Vec<Ipv4Addr>, pub server: Option<Ipv4Addr>, pub secs: u32 }

/// kind 1 = DISCOVER, 3 = REQUEST (for `want`, from its server).
pub fn build(kind: u8, xid: u32, mac: [u8; 6], want: Option<&Lease>) -> Vec<u8> {
    let mut m = vec![0u8; 240];
    m[..4].copy_from_slice(&[1, 1, 6, 0]);
    m[4..8].copy_from_slice(&xid.to_be_bytes());
    m[10] = 0x80; // we have no address yet: please broadcast the answer
    m[28..34].copy_from_slice(&mac);
    m[236..].copy_from_slice(&[99, 130, 83, 99]);
    m.extend([53, 1, kind, 61, 7, 1]);
    m.extend(mac);
    if let Some(l) = want {
        m.extend([50, 4]); m.extend(l.ip.octets());
        if let Some(s) = l.server { m.extend([54, 4]); m.extend(s.octets()) }
    }
    m.extend([55, 4, 1, 3, 6, 51, 12, 7]);
    m.extend(b"sigeros");
    m.push(255);
    m.resize(m.len().max(300), 0);
    m
}

pub fn parse(m: &[u8], xid: u32, mac: [u8; 6]) -> Option<Lease> {
    if m.len() < 240 || m[0] != 2 || m[4..8] != xid.to_be_bytes() || m[28..34] != mac || m[236..240] != [99, 130, 83, 99] { return None }
    let ip4 = |b: &[u8]| Ipv4Addr::new(b[0], b[1], b[2], b[3]);
    let mut l = Lease { kind: 0, ip: ip4(&m[16..20]), mask: Ipv4Addr::new(255, 255, 255, 0), router: None, dns: vec![], server: None, secs: 3600 };
    let mut o = &m[240..];
    loop {
        match *o.first()? {
            0 => { o = &o[1..]; continue }
            255 => break,
            code => {
                let n = *o.get(1)? as usize;
                let v = o.get(2..2 + n)?;
                match code {
                    53 if n == 1 => l.kind = v[0],
                    1 if n == 4 => l.mask = ip4(v),
                    3 if n >= 4 => l.router = Some(ip4(v)),
                    6 => l.dns = v.chunks_exact(4).map(ip4).collect(),
                    54 if n == 4 => l.server = Some(ip4(v)),
                    51 if n == 4 => l.secs = u32::from_be_bytes([v[0], v[1], v[2], v[3]]),
                    _ => {}
                }
                o = &o[2 + n..];
            }
        }
    }
    (l.kind != 0).then_some(l)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn messages() {
        let mac = [2, 0, 0, 0, 0, 9];
        let mut r = build(1, 77, mac, None);
        assert_eq!(parse(&r, 77, mac), None, "a request is not an answer");
        r.truncate(240);
        r[0] = 2;
        r[16..20].copy_from_slice(&[10, 0, 2, 15]);
        r.extend([53, 1, 5, 1, 4, 255, 255, 0, 0, 3, 4, 10, 0, 2, 2, 0, 6, 8, 1, 1, 1, 1, 8, 8, 8, 8, 51, 4, 0, 0, 0, 60, 255]);
        let l = parse(&r, 77, mac).unwrap();
        assert_eq!((l.kind, l.ip.octets(), l.mask.octets(), l.dns.len(), l.secs), (5, [10, 0, 2, 15], [255, 255, 0, 0], 2, 60));
        assert_eq!(parse(&r, 78, mac), None);
        for n in 0..r.len() - 1 { assert_eq!(parse(&r[..n], 77, mac), None, "cut at {n}") }
    }
}
