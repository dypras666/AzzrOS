// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! The remote calls that list shared folders: DCE/RPC with the "srvsvc" interface, both ends of it.
use crate::{from_utf16, utf16};

#[derive(Clone, Debug, PartialEq)]
pub struct Share { pub name: String, pub kind: u32, pub note: String }
pub const DISK: u32 = 0;
pub const PIPE: u32 = 0x8000_0003;

const SRVSVC: [u8; 20] = *b"\xc8\x4f\x32\x4b\x70\x16\xd3\x01\x12\x78\x5a\x47\xbf\x6e\xe1\x88\x03\x00\x00\x00";
const WKSSVC: [u8; 20] = *b"\x98\xd0\xff\x6b\x12\xa1\x10\x36\x98\x33\x46\xc3\xf8\x7e\x34\x5a\x01\x00\x00\x00";
const NDR: [u8; 20] = *b"\x04\x5d\x88\x8a\xeb\x1c\xc9\x11\x9f\xe8\x08\x00\x2b\x10\x48\x60\x02\x00\x00\x00";
const REQUEST: u8 = 0;
const RESPONSE: u8 = 2;
const FAULT: u8 = 3;
const BIND: u8 = 11;
const BIND_ACK: u8 = 12;
const FRAGMENT: u16 = 4280;

fn u16_at(b: &[u8], i: usize) -> Option<u16> { Some(u16::from_le_bytes(b.get(i..i + 2)?.try_into().ok()?)) }
fn u32_at(b: &[u8], i: usize) -> Option<u32> { Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?)) }

/// Writes values the way NDR lays them out.
#[derive(Default)]
struct Out(Vec<u8>);
impl Out {
    fn u32(&mut self, v: u32) -> &mut Self { while self.0.len() % 4 != 0 { self.0.push(0) } self.0.extend(v.to_le_bytes()); self }
    /// A zero-terminated string with its lengths in front.
    fn text(&mut self, s: &str) -> &mut Self {
        let b = utf16(&format!("{s}\0"));
        let n = b.len() as u32 / 2;
        self.u32(n).u32(0).u32(n).0.extend(b);
        self
    }
    fn pointer(&mut self) -> &mut Self { let id = 0x20000 + self.0.len() as u32; self.u32(id) }
}
struct In<'a>(&'a [u8], usize);
impl In<'_> {
    fn u32(&mut self) -> Option<u32> { self.1 = self.1.next_multiple_of(4); self.1 += 4; u32_at(self.0, self.1 - 4) }
    fn text(&mut self) -> Option<String> {
        let (_, skip, n) = (self.u32()?, self.u32()?, self.u32()?);
        let (from, len) = (self.1.checked_add((skip as usize).checked_mul(2)?)?, (n as usize).checked_mul(2)?);
        let b = self.0.get(from..from.checked_add(len)?)?;
        self.1 = from + len;
        Some(from_utf16(b).trim_end_matches('\0').to_string())
    }
}

fn packet(kind: u8, call: u32, body: &[u8]) -> Vec<u8> {
    let mut p = vec![5, 0, kind, 3, 0x10, 0, 0, 0];
    p.extend((16 + body.len() as u16).to_le_bytes());
    p.extend([0, 0]);
    p.extend(call.to_le_bytes());
    p.extend(body);
    p
}

// ---- asking ------------------------------------------------------------------------------------

pub fn bind() -> Vec<u8> {
    let mut b = vec![];
    for v in [FRAGMENT, FRAGMENT, 0, 0, 1, 0, 0, 1] { b.extend(v.to_le_bytes()) }
    b.extend(SRVSVC);
    b.extend(NDR);
    packet(BIND, 1, &b)
}
pub fn bind_accepted(r: &[u8]) -> bool {
    let results = || { let name = u16_at(r, 24)? as usize; u16_at(r, (26 + name).next_multiple_of(4) + 4) };
    r.get(2) == Some(&BIND_ACK) && results() == Some(0)
}
pub fn list_shares(server: &str) -> Vec<u8> {
    let mut o = Out::default();
    o.pointer().text(&format!("\\\\{server}")).u32(1).u32(1).pointer().u32(0).u32(0).u32(u32::MAX).u32(0);
    let mut b = (o.0.len() as u32).to_le_bytes().to_vec();
    b.extend([0, 0, 15, 0]);
    b.extend(o.0);
    packet(REQUEST, 2, &b)
}
/// The length of the packet at the start of `b`, and whether it is the last one of its answer.
pub fn frame(b: &[u8]) -> Option<(usize, bool)> { Some((u16_at(b, 8)? as usize, b.get(3)? & 2 != 0)).filter(|f| f.0 >= 24) }

/// Takes a whole answer, which can be split over several packets.
pub fn parse_shares(mut r: &[u8]) -> Result<Vec<Share>, String> {
    let mut stub = vec![];
    while let Some((n, last)) = frame(r) {
        if r[2] != RESPONSE { return Err(format!("the server refused to list its folders ({:#x})", u32_at(r, 24).unwrap_or(0))) }
        stub.extend(r.get(24..n).ok_or("cut off answer")?);
        r = &r[n..];
        if last { break }
    }
    let read = || {
        let mut i = In(&stub, 0);
        let (_, _, container) = (i.u32()?, i.u32()?, i.u32()?);
        let mut list = vec![];
        if container != 0 {
            let (n, array) = (i.u32()?, i.u32()?);
            if array != 0 {
                i.u32()?;
                // Each entry takes at least 12 bytes, which bounds what a broken answer can claim.
                if n as usize > stub.len() / 12 { return None }
                let heads = (0..n).map(|_| Some((i.u32()?, i.u32()?, i.u32()?))).collect::<Option<Vec<_>>>()?;
                for (name, kind, note) in heads {
                    list.push(Share { name: if name != 0 { i.text()? } else { String::new() }, kind, note: if note != 0 { i.text()? } else { String::new() } })
                }
            }
        }
        Some(list)
    };
    let list = read().ok_or("the list of folders was not understood")?;
    match u32_at(&stub, stub.len().wrapping_sub(4)) { Some(0) => Ok(list), Some(5) => Err("access denied".into()), e => Err(format!("the server answered with error {}", e.unwrap_or(0))) }
}

// ---- answering ---------------------------------------------------------------------------------

/// One opened pipe of a client that looks around on this computer.
#[derive(Default)]
pub struct Pipe { workstation: bool, pub answer: Vec<u8> }

impl Pipe {
    /// Works out the answer to one packet; it waits in `answer` until it is fetched.
    pub fn ask(&mut self, q: &[u8], host: &str, shares: &[Share]) {
        let call = u32_at(q, 12).unwrap_or(0);
        self.answer = match q.get(2) {
            Some(&BIND) => self.bind(q, call).unwrap_or_else(|| packet(13, call, &[0; 4])),
            Some(&REQUEST) => match self.call(q, host, shares) {
                Some(o) => { let mut b = (o.0.len() as u32).to_le_bytes().to_vec(); b.extend([0; 4]); b.extend(o.0); packet(RESPONSE, call, &b) }
                None => { let mut b = vec![0; 8]; b.extend(0x1c01_0002u32.to_le_bytes()); b.extend([0; 4]); packet(FAULT, call, &b) }
            },
            _ => vec![],
        };
    }
    fn bind(&mut self, q: &[u8], call: u32) -> Option<Vec<u8>> {
        let mut results = vec![];
        let mut at = 28;
        for _ in 0..*q.get(24)? {
            let syntaxes = *q.get(at + 2)? as usize;
            let service = q.get(at + 4..at + 24)?;
            let known = service == SRVSVC || service == WKSSVC;
            let speaks_ndr = (0..syntaxes).any(|k| q.get(at + 24 + k * 20..at + 44 + k * 20) == Some(&NDR));
            if known && speaks_ndr { self.workstation = service == WKSSVC; results.extend([0; 4]); results.extend(NDR) }
            else { results.extend([2, 0, if known { 2 } else { 1 }, 0]); results.extend([0; 20]) }
            at += 24 + syntaxes * 20;
        }
        let pipe = if self.workstation { "\\PIPE\\wkssvc\0" } else { "\\PIPE\\srvsvc\0" };
        let mut b = vec![];
        for v in [FRAGMENT, FRAGMENT, 1, 0, pipe.len() as u16] { b.extend(v.to_le_bytes()) }
        b.extend(pipe.bytes());
        while b.len() % 4 != 0 { b.push(0) }
        b.extend([*q.get(24)?, 0, 0, 0]);
        b.extend(results);
        Some(packet(BIND_ACK, call, &b))
    }
    fn call(&self, q: &[u8], host: &str, shares: &[Share]) -> Option<Out> {
        let mut i = In(q.get(24..)?, 0);
        if i.u32()? != 0 { i.text()?; }
        let mut o = Out::default();
        const BAD_LEVEL: u32 = 124;
        match (self.workstation, u16_at(q, 22)?) {
            (false, 15) => {
                let level = i.u32()?;
                o.u32(level).u32(level);
                if level > 1 { o.u32(0).u32(0).u32(0).u32(BAD_LEVEL); return Some(o) }
                o.pointer().u32(shares.len() as u32).pointer().u32(shares.len() as u32);
                for s in shares { o.pointer(); if level == 1 { o.u32(s.kind).pointer(); } }
                for s in shares { o.text(&s.name); if level == 1 { o.text(&s.note); } }
                o.u32(shares.len() as u32).u32(0).u32(0);
            }
            (false, 16) => {
                let (name, level) = (i.text()?, i.u32()?);
                o.u32(level);
                match shares.iter().find(|s| s.name.to_lowercase() == name.to_lowercase()) {
                    None => { o.u32(0).u32(2310); }
                    Some(s) if level <= 1 => { o.pointer().pointer(); if level == 1 { o.u32(s.kind).pointer(); } o.text(&s.name); if level == 1 { o.text(&s.note); } o.u32(0); }
                    Some(_) if level == 1005 => { o.pointer().u32(0).u32(0); }
                    Some(_) => { o.u32(0).u32(BAD_LEVEL); }
                }
            }
            (false, 21) => {
                let level = i.u32()?;
                o.u32(level);
                match level {
                    100 => { o.pointer().u32(500).pointer().text(host).u32(0); }
                    101 => { o.pointer().u32(500).pointer().u32(10).u32(0).u32(0x9003).pointer().text(host).text("SigerOS").u32(0); }
                    _ => { o.u32(0).u32(BAD_LEVEL); }
                }
            }
            (true, 0) => {
                let level = i.u32()?;
                o.u32(level);
                if level == 100 { o.pointer().u32(500).pointer().pointer().u32(10).u32(0).text(host).text("WORKGROUP").u32(0); } else { o.u32(0).u32(BAD_LEVEL); }
            }
            _ => return None,
        }
        Some(o)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn both_ends_understand_each_other() {
        let shares = vec![Share { name: "Publik".into(), kind: DISK, note: "Berkas bersama — é".into() }, Share { name: "IPC$".into(), kind: PIPE, note: String::new() }];
        let mut p = Pipe::default();
        p.ask(&bind(), "sigeros", &shares);
        assert!(bind_accepted(&p.answer));
        p.ask(&list_shares("192.168.1.5"), "sigeros", &shares);
        assert_eq!(parse_shares(&p.answer).unwrap(), shares);
        p.ask(&list_shares("x"), "sigeros", &[]);
        assert_eq!(parse_shares(&p.answer).unwrap(), []);
    }
    #[test]
    fn broken_packets_do_no_harm() {
        let shares = vec![Share { name: "Publik".into(), kind: DISK, note: "a".into() }];
        let mut p = Pipe::default();
        p.ask(&bind(), "h", &shares);
        let (q, mut seed) = (list_shares("server"), 7u32);
        p.ask(&q, "h", &shares);
        let good = p.answer.clone();
        for n in 0..q.len() { p.ask(&q[..n], "h", &shares) }
        for n in 0..good.len() { let _ = parse_shares(&good[..n]); let _ = bind_accepted(&good[..n]); }
        for _ in 0..20000 {
            let (mut a, mut b, mut c) = (good.clone(), q.clone(), bind());
            for _ in 0..3 { for v in [&mut a, &mut b, &mut c] { seed = seed.wrapping_mul(1664525).wrapping_add(1013904223); let n = v.len(); v[(seed >> 8) as usize % n] = seed as u8 } }
            let _ = parse_shares(&a);
            p.ask(&b, "h", &shares);
            p.ask(&c, "h", &shares);
        }
    }
}
