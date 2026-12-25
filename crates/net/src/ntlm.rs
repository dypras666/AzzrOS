// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! Proves a password to a Windows-style server without sending it: NTLMv2, wrapped in SPNEGO.
use crate::{split_user, utf16};
use hmac::{Hmac, KeyInit, Mac};
use md4::{Digest, Md4};

pub fn hmac_md5(key: &[u8], parts: &[&[u8]]) -> [u8; 16] {
    let mut m = <Hmac<md5::Md5> as KeyInit>::new_from_slice(key).expect("any length will do");
    for p in parts { m.update(p) }
    m.finalize().into_bytes().into()
}
/// What Windows stores in place of a password.
pub fn password_hash(password: &str) -> [u8; 16] { Md4::digest(utf16(password)).into() }

fn rc4(key: &[u8], data: &[u8]) -> Vec<u8> {
    let mut s: [u8; 256] = std::array::from_fn(|i| i as u8);
    let mut j = 0u8;
    for i in 0..256 { j = j.wrapping_add(s[i]).wrapping_add(key[i % key.len()]); s.swap(i, j as usize) }
    let (mut i, mut j) = (0u8, 0u8);
    data.iter().map(|b| {
        i = i.wrapping_add(1);
        j = j.wrapping_add(s[i as usize]);
        s.swap(i as usize, j as usize);
        b ^ s[s[i as usize].wrapping_add(s[j as usize]) as usize]
    }).collect()
}

const FLAGS: u32 = 0xe288_8235; // 56 and 128 bit, key exchange, version, target info, extended security, always sign, NTLM, sign, seal, target, Unicode
pub const OID: [u8; 12] = *b"\x06\x0a\x2b\x06\x01\x04\x01\x82\x37\x02\x02\x0a";

/// One DER element.
fn der(tag: u8, body: &[u8]) -> Vec<u8> {
    let mut v = vec![tag];
    match body.len() { n @ 0..=127 => v.push(n as u8), n @ 128..=255 => v.extend([0x81, n as u8]), n => { v.push(0x82); v.extend((n as u16).to_be_bytes()) } }
    v.extend(body);
    v
}

pub struct Client { hello: Vec<u8> }
impl Client {
    pub fn new() -> Self {
        let mut hello = b"NTLMSSP\0\x01\0\0\0".to_vec();
        hello.extend(FLAGS.to_le_bytes());
        hello.extend([0; 16]);
        hello.extend([10, 0, 0, 0, 0, 0, 0, 15]);
        Client { hello }
    }
    /// The first message, offering NTLM as the only way to sign in.
    pub fn first(&self) -> Vec<u8> {
        let token = [der(0xa0, &der(0x30, &OID)), der(0xa2, &der(0x04, &self.hello))].concat();
        der(0x60, &[&b"\x06\x06\x2b\x06\x01\x05\x05\x02"[..], &der(0xa0, &der(0x30, &token))].concat())
    }
    /// The answer to the server's challenge, and the key for signing what follows.
    pub fn answer(&self, reply: &[u8], user: &str, password: &str, target: &str) -> Option<(Vec<u8>, [u8; 16])> {
        let from = reply.windows(12).position(|w| w == b"NTLMSSP\0\x02\0\0\0")?;
        let c = &reply[from..];
        let field = |at: usize| -> Option<&[u8]> {
            let len = u16::from_le_bytes(c.get(at..at + 2)?.try_into().ok()?) as usize;
            let off = u32::from_le_bytes(c.get(at + 4..at + 8)?.try_into().ok()?) as usize;
            c.get(off..off.checked_add(len)?)
        };
        // The challenge can be followed by more of the wrapper; the check at the end covers only the message itself.
        let end = [12, 40].into_iter().filter_map(|a| Some(u32::from_le_bytes(c.get(a + 4..a + 8)?.try_into().ok()?) as usize + field(a)?.len())).max()?;
        let c = c.get(..end.max(48))?;
        let flags = u32::from_le_bytes(c[20..24].try_into().ok()?) & FLAGS;
        let challenge = &c[24..32];

        let (mut info, mut time, mut rest) = (vec![], None, field(40)?);
        while let [i0, i1, n0, n1, tail @ ..] = rest {
            let (id, n) = (u16::from_le_bytes([*i0, *i1]), u16::from_le_bytes([*n0, *n1]) as usize);
            if id == 0 { break }
            let v = tail.get(..n)?;
            if id == 7 { time = Some(<[u8; 8]>::try_from(v).ok()?) }
            if id != 6 && id != 9 { info.extend(&rest[..4 + n]) }
            rest = &tail[n..];
        }
        let has_time = time.is_some();
        if has_time {
            let name = utf16(&format!("cifs/{target}"));
            info.extend([6, 0, 4, 0, 2, 0, 0, 0, 9, 0]);
            info.extend((name.len() as u16).to_le_bytes());
            info.extend(name);
        }
        info.extend([0; 4]);
        let time = time.unwrap_or_else(|| {
            let since_1601 = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64 / 100) + 116_444_736_000_000_000;
            since_1601.to_le_bytes()
        });

        let (domain, name) = split_user(user);
        let own: [u8; 8] = crate::random();
        let key = hmac_md5(&password_hash(password), &[&utf16(&name.to_uppercase()), &utf16(domain)]);
        let blob = [&[1, 1, 0, 0, 0, 0, 0, 0][..], &time, &own, &[0; 4], &info, &[0; 4]].concat();
        let proof = hmac_md5(&key, &[challenge, &blob]);
        let base = hmac_md5(&key, &[&proof]);
        let lm = if has_time { vec![0; 24] } else { [&hmac_md5(&key, &[challenge, &own])[..], &own].concat() };
        let exchange = flags & 0x4000_0000 != 0;
        let session: [u8; 16] = if exchange { crate::random() } else { base };
        let sealed = if exchange { rc4(&base, &session) } else { vec![] };

        const HEAD: usize = 88;
        let (mut head, mut body) = (b"NTLMSSP\0\x03\0\0\0".to_vec(), Vec::<u8>::new());
        for part in [&lm[..], &[&proof[..], &blob].concat(), &utf16(domain), &utf16(name), &utf16("SIGEROS"), &sealed] {
            let n = (part.len() as u16).to_le_bytes();
            head.extend([n, n].concat());
            head.extend(((HEAD + body.len()) as u32).to_le_bytes());
            body.extend(part);
        }
        head.extend(flags.to_le_bytes());
        head.extend([10, 0, 0, 0, 0, 0, 0, 15]);
        head.extend([0; 16]);
        head.extend(body);
        if has_time { let check = hmac_md5(&session, &[&self.hello, c, &head]); head[72..88].copy_from_slice(&check) }
        Some((der(0xa1, &der(0x30, &der(0xa2, &der(0x04, &head)))), session))
    }
}
impl Default for Client { fn default() -> Self { Self::new() } }

#[cfg(test)]
mod tests {
    use super::*;
    /// The worked example in Microsoft's MS-NLMP, section 4.2.
    #[test]
    fn published_values() {
        assert_eq!(password_hash("Password"), *b"\xa4\xf4\x9c\x40\x65\x10\xbd\xca\xb6\x82\x4e\xe7\xc3\x0f\xd8\x52");
        assert_eq!(hmac_md5(&password_hash("Password"), &[&utf16("USER"), &utf16("Domain")]), *b"\x0c\x86\x8a\x40\x3b\xfd\x7a\x93\xa3\x00\x1e\xf2\x2e\xf0\x2e\x3f");
        assert_eq!(rc4(b"Key", b"Plaintext"), b"\xbb\xf3\x16\xe8\xd9\x40\xaf\x0a\xd3");
    }
    #[test]
    fn broken_challenges_do_no_harm() {
        let mut c = b"NTLMSSP\0\x02\0\0\0\x04\0\x04\0\x38\0\0\0".to_vec();
        c.extend(FLAGS.to_le_bytes());
        c.extend(b"\x01\x02\x03\x04\x05\x06\x07\x08\0\0\0\0\0\0\0\0\x18\0\x18\0\x3c\0\0\0\x0a\0\0\0\0\0\0\x0f");
        c.extend(b"S\0V\0\x02\0\x04\0S\0V\0\x07\0\x08\0\x01\x02\x03\x04\x05\x06\x07\x08\0\0\0\0");
        let k = Client::new();
        assert!(k.answer(&c, "a", "b", "h").is_some());
        for n in 0..c.len() { k.answer(&c[..n], "a", "b", "h"); }
        for i in 12..c.len() { for v in [0, 1, 0x7f, 0xff] { let mut x = c.clone(); x[i] = v; k.answer(&x, "a", "b", "h"); } }
    }
}
