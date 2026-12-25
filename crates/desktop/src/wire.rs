// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! What the desktop and the program that talks to a remote computer say to each other over a socket.
//! They are separate programs, so that a broken answer from the network cannot take the desktop down.

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Start { pub windows: bool, pub host: String, pub user: String, pub password: String, pub w: u16, pub h: u16, pub known_hosts: String }

/// From the desktop to the remote computer.
#[derive(Clone, PartialEq, Debug)]
pub enum Ask {
    Start(Start),
    /// Bit 0 is the left button, bit 1 the middle one, bit 2 the right one.
    Pointer { x: u16, y: u16, buttons: u8 },
    Wheel(i8),
    /// An evdev key code.
    Key { code: u16, down: bool },
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Reason { Unreachable, Login, Unsupported, NewIdentity, Ended, Other }
const REASONS: [Reason; 6] = [Reason::Unreachable, Reason::Login, Reason::Unsupported, Reason::NewIdentity, Reason::Ended, Reason::Other];

/// From the remote computer to the desktop.
#[derive(Clone, PartialEq, Debug)]
pub enum Tell { Size(u16, u16), Pixels { x: u16, y: u16, w: u16, h: u16, px: Vec<u32> }, Failed(Reason, String) }

const MOST: usize = 256 << 20;
fn pack(kind: u8, body: &[&[u8]]) -> Vec<u8> {
    let n: usize = body.iter().map(|b| b.len()).sum();
    let mut v = Vec::with_capacity(5 + n);
    v.push(kind);
    v.extend((n as u32).to_le_bytes());
    for b in body { v.extend_from_slice(b) }
    v
}
/// Length of the message at the start of `b`; nothing while it is incomplete.
fn whole(b: &[u8]) -> Result<Option<usize>, ()> {
    let Some(n) = b.get(1..5) else { return Ok(None) };
    let n = u32::from_le_bytes([n[0], n[1], n[2], n[3]]) as usize;
    if n > MOST { return Err(()) }
    Ok((b.len() >= 5 + n).then_some(5 + n))
}
fn u16_at(b: &[u8], i: usize) -> Option<u16> { Some(u16::from_le_bytes([*b.get(i)?, *b.get(i + 1)?])) }

impl Ask {
    pub fn encode(&self) -> Vec<u8> {
        match self {
            Ask::Start(s) => {
                let mut b = vec![s.windows as u8];
                for v in [s.w, s.h] { b.extend(v.to_le_bytes()) }
                for t in [&s.host, &s.user, &s.password, &s.known_hosts] { b.extend((t.len() as u16).to_le_bytes()); b.extend(t.bytes()) }
                pack(0, &[&b])
            }
            Ask::Pointer { x, y, buttons } => pack(1, &[&x.to_le_bytes(), &y.to_le_bytes(), &[*buttons]]),
            Ask::Wheel(d) => pack(2, &[&[*d as u8]]),
            Ask::Key { code, down } => pack(3, &[&code.to_le_bytes(), &[*down as u8]]),
        }
    }
    /// Takes one message off the front of `buf`.
    pub fn take(buf: &mut Vec<u8>) -> Result<Option<Ask>, ()> {
        let Some(n) = whole(buf)? else { return Ok(None) };
        let m: Vec<u8> = buf.drain(..n).collect();
        let b = &m[5..];
        let read = || Some(match m[0] {
            0 => {
                let mut at = 5;
                let mut text = || { let n = u16_at(b, at)? as usize; let t = String::from_utf8(b.get(at + 2..at + 2 + n)?.to_vec()).ok()?; at += 2 + n; Some(t) };
                let (host, user, password, known_hosts) = (text()?, text()?, text()?, text()?);
                Ask::Start(Start { windows: b[0] != 0, w: u16_at(b, 1)?, h: u16_at(b, 3)?, host, user, password, known_hosts })
            }
            1 => Ask::Pointer { x: u16_at(b, 0)?, y: u16_at(b, 2)?, buttons: *b.get(4)? },
            2 => Ask::Wheel(*b.first()? as i8),
            3 => Ask::Key { code: u16_at(b, 0)?, down: *b.get(2)? != 0 },
            _ => return None,
        });
        read().map(Some).ok_or(())
    }
}

impl Tell {
    pub fn encode(&self) -> Vec<u8> {
        match self {
            Tell::Size(w, h) => pack(0, &[&w.to_le_bytes(), &h.to_le_bytes()]),
            Tell::Pixels { x, y, w, h, px } => {
                let mut b = Vec::with_capacity(8 + px.len() * 4);
                for v in [x, y, w, h] { b.extend(v.to_le_bytes()) }
                for p in px { b.extend(p.to_le_bytes()) }
                pack(1, &[&b])
            }
            Tell::Failed(r, s) => pack(2, &[&[REASONS.iter().position(|x| x == r).unwrap_or(5) as u8], s.as_bytes()]),
        }
    }
    /// Reads the message at `at` and moves past it.
    pub fn next(buf: &[u8], at: &mut usize) -> Result<Option<Tell>, ()> {
        let m = &buf[*at..];
        let Some(n) = whole(m)? else { return Ok(None) };
        *at += n;
        let b = &m[5..n];
        let read = || Some(match m[0] {
            0 => Tell::Size(u16_at(b, 0)?, u16_at(b, 2)?),
            1 => {
                let (x, y, w, h) = (u16_at(b, 0)?, u16_at(b, 2)?, u16_at(b, 4)?, u16_at(b, 6)?);
                let px: Vec<u32> = b[8..].chunks_exact(4).map(|p| u32::from_le_bytes([p[0], p[1], p[2], p[3]])).collect();
                if px.len() != w as usize * h as usize { return None }
                Tell::Pixels { x, y, w, h, px }
            }
            2 => Tell::Failed(*REASONS.get(*b.first()? as usize)?, String::from_utf8_lossy(&b[1..]).into_owned()),
            _ => return None,
        });
        read().map(Some).ok_or(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn messages_survive_the_trip() {
        let asks = [Ask::Start(Start { windows: true, host: "pc".into(), user: "budi".into(), password: "é,=".into(), w: 1280, h: 800, known_hosts: "/x".into() }), Ask::Pointer { x: 3, y: 700, buttons: 5 }, Ask::Wheel(-2), Ask::Key { code: 30, down: true }];
        let mut b: Vec<u8> = asks.iter().flat_map(Ask::encode).collect();
        b.extend([1, 5]);
        for a in &asks { assert_eq!(Ask::take(&mut b), Ok(Some(a.clone()))) }
        assert_eq!(Ask::take(&mut b), Ok(None));
        let tells = [Tell::Size(4, 2), Tell::Pixels { x: 1, y: 0, w: 2, h: 1, px: vec![0xff112233, 7] }, Tell::Failed(Reason::Login, "no".into())];
        let (b, mut at) = (tells.iter().flat_map(Tell::encode).collect::<Vec<u8>>(), 0);
        for t in &tells { assert_eq!(Tell::next(&b, &mut at), Ok(Some(t.clone()))) }
        assert_eq!(Tell::next(&b, &mut at), Ok(None));
        assert_eq!(Tell::next(&[1, 9, 0, 0, 0, 0, 0, 0, 0, 9, 0, 9, 0, 0], &mut 0), Err(()));
        assert_eq!(Tell::next(&[1, 255, 255, 255, 255], &mut 0), Err(()));
    }
}
