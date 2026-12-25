// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! Just enough of an SMB2 client to sign in and list the shared folders. The kernel does the rest once one is mounted.
use crate::{ntlm, resolve, rpc, utf16};
use hmac::{Hmac, KeyInit, Mac};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

#[derive(Debug, PartialEq)]
pub enum Error { Unreachable(String), Login, Denied, Other(String) }
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self { Error::Unreachable(e) => write!(f, "cannot be reached: {e}"), Error::Login => f.write_str("wrong user name or password"), Error::Denied => f.write_str("access denied"), Error::Other(e) => f.write_str(e) }
    }
}
type Res<T> = Result<T, Error>;
fn odd(s: &str) -> Error { Error::Other(format!("unexpected answer: {s}")) }

const PENDING: u32 = 0x103;
const MORE: u32 = 0x8000_0005;
const CONTINUE: u32 = 0xc000_0016;

struct Session { net: TcpStream, next: u64, id: u64, tree: u32, key: Option<[u8; 16]> }
struct Reply { status: u32, session: u64, tree: u32, flags: u32, body: Vec<u8> }

fn u16_at(b: &[u8], i: usize) -> Res<usize> { b.get(i..i + 2).map(|x| u16::from_le_bytes([x[0], x[1]]) as usize).ok_or_else(|| odd("too short")) }
fn u32_at(b: &[u8], i: usize) -> Res<u32> { b.get(i..i + 4).map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]])).ok_or_else(|| odd("too short")) }
fn u64_at(b: &[u8], i: usize) -> Res<u64> { Ok(u32_at(b, i)? as u64 | (u32_at(b, i + 4)? as u64) << 32) }
/// Offsets in SMB2 count from the start of the 64-byte header.
fn slice(body: &[u8], off: usize, len: usize) -> Res<&[u8]> { off.checked_sub(64).and_then(|o| body.get(o..o.checked_add(len)?)).ok_or_else(|| odd("bad offset")) }

fn sign(key: &[u8; 16], msg: &[u8]) -> [u8; 16] {
    let mut m = <Hmac<sha2::Sha256> as KeyInit>::new_from_slice(key).expect("any length will do");
    m.update(msg);
    m.finalize().into_bytes()[..16].try_into().expect("32 bytes")
}

impl Session {
    fn connect(host: &str) -> Res<Self> {
        let (name, port) = resolve::split_port(host, 445);
        let gone = |e: std::io::Error| Error::Unreachable(e.to_string());
        let net = TcpStream::connect_timeout(&resolve::lookup(name, port).map_err(gone)?, Duration::from_secs(6)).map_err(gone)?;
        let _ = (net.set_read_timeout(Some(Duration::from_secs(10))), net.set_write_timeout(Some(Duration::from_secs(10))));
        Ok(Session { net, next: 0, id: 0, tree: 0, key: None })
    }
    fn call(&mut self, command: u16, body: &[u8]) -> Res<Reply> {
        let mut m = b"\xfeSMB\x40\0\x01\0\0\0\0\0".to_vec();
        m.extend(command.to_le_bytes());
        m.extend(32u16.to_le_bytes());
        m.extend(if self.key.is_some() { 8u32 } else { 0 }.to_le_bytes());
        m.extend([0; 4]);
        m.extend(self.next.to_le_bytes());
        m.extend(0xfeffu32.to_le_bytes());
        m.extend(self.tree.to_le_bytes());
        m.extend(self.id.to_le_bytes());
        m.extend([0; 16]);
        m.extend(body);
        if let Some(k) = &self.key { let s = sign(k, &m); m[48..64].copy_from_slice(&s) }
        let lost = |e: std::io::Error| Error::Unreachable(e.to_string());
        self.net.write_all(&[&(m.len() as u32).to_be_bytes()[..], &m].concat()).map_err(lost)?;
        let id = self.next;
        self.next += 1;
        loop {
            let mut n = [0; 4];
            self.net.read_exact(&mut n).map_err(lost)?;
            let n = u32::from_be_bytes(n) as usize;
            if !(64..1 << 20).contains(&n) { return Err(odd("not SMB2")) }
            let mut r = vec![0; n];
            self.net.read_exact(&mut r).map_err(lost)?;
            if r[..4] != *b"\xfeSMB" { return Err(odd("not SMB2")) }
            let status = u32_at(&r, 8)?;
            if status == PENDING || u64_at(&r, 24)? != id { continue }
            if let Some(k) = &self.key {
                let claimed: [u8; 16] = r[48..64].try_into().expect("16 bytes");
                r[48..64].fill(0);
                if u32_at(&r, 16)? & 8 == 0 || sign(k, &r) != claimed { return Err(odd("the signature is wrong")) }
            }
            return Ok(Reply { status, session: u64_at(&r, 40)?, tree: u32_at(&r, 36)?, flags: u16_at(&r, 64 + 2).unwrap_or(0) as u32, body: r.split_off(64) });
        }
    }
    fn login(&mut self, host: &str, user: &str, password: &str) -> Res<()> {
        let mut b = vec![36, 0, 2, 0, 2, 0, 0, 0, 0, 0, 0, 0];
        b.extend(crate::random::<16>());
        b.extend([0; 8]);
        b.extend([0x02, 0x02, 0x10, 0x02]);
        let r = self.call(0, &b)?;
        if r.status != 0 { return Err(Error::Other(format!("the server does not speak SMB 2 ({:#x})", r.status))) }
        let must_sign = r.body.get(2).is_some_and(|m| m & 2 != 0);
        let ntlm = ntlm::Client::new();
        let mut token = ntlm.first();
        let mut key = None;
        for round in 0..2 {
            let mut b = vec![25, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 88, 0];
            b.extend((token.len() as u16).to_le_bytes());
            b.extend([0; 8]);
            b.extend(&token);
            let r = self.call(1, &b)?;
            self.id = r.session;
            match r.status {
                CONTINUE if round == 0 => {
                    let reply = slice(&r.body, u16_at(&r.body, 4)?, u16_at(&r.body, 6)?)?;
                    let (t, k) = ntlm.answer(reply, user, password, host).ok_or_else(|| odd("no NTLM challenge"))?;
                    (token, key) = (t, Some(k));
                }
                0 => {
                    // A guest or anonymous session has no secret to sign with.
                    if r.flags & 3 == 0 { self.key = key } else if must_sign { return Err(Error::Login) }
                    return Ok(());
                }
                0xc000_006d | 0xc000_006a | 0xc000_0064 | 0xc000_006e | 0xc000_0071 | 0xc000_0072 | 0xc000_0234 => return Err(Error::Login),
                0xc000_0022 => return Err(Error::Denied),
                s => return Err(Error::Other(format!("signing in failed ({s:#x})"))),
            }
        }
        Err(Error::Login)
    }
    fn tree(&mut self, path: &str) -> Res<()> {
        let p = utf16(path);
        let mut b = vec![9, 0, 0, 0, 72, 0];
        b.extend((p.len() as u16).to_le_bytes());
        b.extend(p);
        let r = self.call(3, &b)?;
        self.tree = r.tree;
        match r.status { 0 => Ok(()), 0xc000_0022 => Err(Error::Denied), s => Err(Error::Other(format!("{path} cannot be opened ({s:#x})"))) }
    }
    /// Opens a named pipe and returns its handle.
    fn pipe(&mut self, name: &str) -> Res<[u8; 16]> {
        let n = utf16(name);
        let mut b = vec![57, 0, 0, 0, 2, 0, 0, 0];
        b.extend([0; 16]);
        for v in [0x0012_019fu32, 0, 7, 1, 0] { b.extend(v.to_le_bytes()) }
        b.extend(120u16.to_le_bytes());
        b.extend((n.len() as u16).to_le_bytes());
        b.extend([0; 8]);
        b.extend(n);
        let r = self.call(5, &b)?;
        match r.status { 0 => r.body.get(64..80).and_then(|x| x.try_into().ok()).ok_or_else(|| odd("no handle")), 0xc000_0022 => Err(Error::Denied), s => Err(Error::Other(format!("the folder list is not available ({s:#x})"))) }
    }
    /// Sends one packet into the pipe and collects the answer.
    fn ask(&mut self, h: &[u8; 16], q: &[u8]) -> Res<Vec<u8>> {
        let mut b = vec![57, 0, 0, 0];
        b.extend(0x0011_c017u32.to_le_bytes());
        b.extend(h);
        for v in [120, q.len() as u32, 0, 0, 0, 65536, 1, 0] { b.extend(v.to_le_bytes()) }
        b.extend(q);
        let r = self.call(11, &b)?;
        if r.status != 0 && r.status != MORE { return Err(Error::Other(format!("the folder list failed ({:#x})", r.status))) }
        let mut out = slice(&r.body, u32_at(&r.body, 32)? as usize, u32_at(&r.body, 36)? as usize)?.to_vec();
        // A long answer comes in several packets, and the later ones have to be read out of the pipe.
        while !complete(&out) {
            let mut b = vec![49, 0, 80, 0];
            b.extend(65536u32.to_le_bytes());
            b.extend([0; 8]);
            b.extend(h);
            b.extend([0; 17]);
            let r = self.call(8, &b)?;
            if r.status != 0 && r.status != MORE { return Err(Error::Other(format!("the folder list stopped ({:#x})", r.status))) }
            let more = slice(&r.body, *r.body.get(2).ok_or_else(|| odd("too short"))? as usize, u32_at(&r.body, 4)? as usize)?;
            if more.is_empty() || out.len() > 4 << 20 { return Err(odd("cut off list")) }
            out.extend(more);
        }
        Ok(out)
    }
}
fn complete(mut b: &[u8]) -> bool {
    while let Some((n, last)) = rpc::frame(b) { if b.len() < n { return false } if last { return true } b = &b[n..] }
    // Something that is not a packet at all will not get better by waiting.
    b.len() >= 24
}

/// The folders `host` shares with this user. An empty user name signs in as a guest.
pub fn shares(host: &str, user: &str, password: &str) -> Res<Vec<rpc::Share>> {
    let mut s = Session::connect(host)?;
    let name = resolve::split_port(host, 445).0;
    s.login(name, if user.is_empty() { "Guest" } else { user }, password)?;
    s.tree(&format!("\\\\{name}\\IPC$"))?;
    let h = s.pipe("srvsvc")?;
    if !rpc::bind_accepted(&s.ask(&h, &rpc::bind())?) { return Err(odd("no folder list service")) }
    let list = rpc::parse_shares(&s.ask(&h, &rpc::list_shares(name))?).map_err(Error::Other)?;
    // Folders whose name ends in $ are hidden on purpose.
    Ok(list.into_iter().filter(|s| s.kind & 0xff == rpc::DISK && !s.name.ends_with('$')).collect())
}
