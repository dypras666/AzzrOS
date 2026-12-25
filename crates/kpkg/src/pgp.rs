// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! Just enough OpenPGP to check a clear-signed file against one RSA key.
use num_bigint::BigUint;
use sha2::{Digest, Sha256, Sha512};

/// Armbian's repository key, 8CFA83D1 3EB2181E EF5843E4 1EB30FAF 236099FE: the same on apt.armbian.com and in armbian/build.
pub const ARMBIAN: &str = include_str!("armbian.key");

fn base64(s: &str) -> Option<Vec<u8>> {
    let (mut out, mut acc, mut n) = (vec![], 0u32, 0);
    for c in s.bytes() {
        let v = match c { b'A'..=b'Z' => c - b'A', b'a'..=b'z' => c - b'a' + 26, b'0'..=b'9' => c - b'0' + 52, b'+' => 62, b'/' => 63, b'=' => break, _ => return None };
        acc = acc << 6 | v as u32;
        n += 6;
        if n >= 8 { n -= 8; out.push((acc >> n) as u8) }
    }
    Some(out)
}

/// The bytes inside "-----BEGIN PGP …-----". The checksum line only guards against typing errors.
fn armour(t: &str) -> Option<Vec<u8>> {
    let mut l = t.lines().map(str::trim_end).skip_while(|l| !l.starts_with("-----BEGIN PGP ")).skip(1);
    for h in l.by_ref() { if h.is_empty() { break } }
    base64(&l.take_while(|l| !l.starts_with('=') && !l.starts_with("-----END")).collect::<String>())
}

fn packets(mut d: &[u8]) -> Option<Vec<(u8, &[u8])>> {
    let mut out = vec![];
    while let Some((&h, r)) = d.split_first() {
        let num = |n: usize| r.get(..n).map(|b| b.iter().fold(0usize, |a, b| a << 8 | *b as usize));
        let (tag, skip, len) = if h & 0x40 != 0 {
            let a = *r.first()? as usize;
            match a { 0..=191 => (h & 63, 1, a), 192..=223 => (h & 63, 2, (a - 192 << 8) + *r.get(1)? as usize + 192), 255 => (h & 63, 5, num(5)? & 0xffff_ffff), _ => return None }
        } else { let n = match h & 3 { 0 => 1, 1 => 2, 2 => 4, _ => return None }; (h >> 2 & 15, n, num(n)?) };
        out.push((tag, r.get(skip..skip.checked_add(len)?)?));
        d = &r[skip + len..];
    }
    Some(out)
}

fn mpi<'a>(d: &mut &'a [u8]) -> Option<&'a [u8]> {
    let n = (u16::from_be_bytes([*d.first()?, *d.get(1)?]) as usize).div_ceil(8);
    let v = d.get(2..2 + n)?;
    *d = &d[2 + n..];
    Some(v)
}

fn rsa_key(armoured: &str) -> Option<(BigUint, BigUint)> {
    let raw = armour(armoured)?;
    let k = packets(&raw)?.into_iter().find(|p| p.0 == 6)?.1;
    if k.first() != Some(&4) || k.get(5) != Some(&1) { return None }
    let mut r = k.get(6..)?;
    let (n, e) = (mpi(&mut r)?, mpi(&mut r)?);
    Some((BigUint::from_bytes_be(n), BigUint::from_bytes_be(e)))
}

fn good(sig: &[u8], text: &[u8], (n, e): &(BigUint, BigUint)) -> Option<bool> {
    // Version 4, over text or bytes, made with RSA.
    if sig.first() != Some(&4) || !matches!(sig.get(1), Some(0 | 1)) || sig.get(2) != Some(&1) { return None }
    let two = |at: usize| Some(u16::from_be_bytes([*sig.get(at)?, *sig.get(at + 1)?]) as usize);
    let hashed = 6 + two(4)?;
    let mut rest = sig.get(hashed + 2 + two(hashed)? + 2..)?;
    let head = sig.get(..hashed)?;
    let tail = [&[4, 0xff][..], &(hashed as u32).to_be_bytes()].concat();
    // The structure that says which hash this is, as fixed by PKCS #1.
    let (id, kind, hash): (&[u8], u8, Vec<u8>) = match sig[3] {
        8 => (&[0x30, 0x31, 0x30, 0x0d, 0x06, 0x09], 1, Sha256::new().chain_update(text).chain_update(head).chain_update(&tail).finalize().to_vec()),
        10 => (&[0x30, 0x51, 0x30, 0x0d, 0x06, 0x09], 3, Sha512::new().chain_update(text).chain_update(head).chain_update(&tail).finalize().to_vec()),
        _ => return None,
    };
    let info = [id, &[0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, kind, 0x05, 0x00, 0x04, hash.len() as u8], &hash].concat();
    let size = n.bits().div_ceil(8) as usize;
    if size < 256 { return None }
    // Build the one correct answer and compare all of it: parsing the padding is how such checks get fooled.
    let mut want = vec![0xff; size];
    want[..2].copy_from_slice(&[0, 1]);
    want[size - info.len() - 1] = 0;
    want[size - info.len()..].copy_from_slice(&info);
    let s = BigUint::from_bytes_be(mpi(&mut rest)?);
    Some(s < *n && s.modpow(e, n) == BigUint::from_bytes_be(&want))
}

/// The text of a clear-signed file, if `key` signed it. Nothing outside the signed part is returned.
pub fn verified(file: &str, key: &str) -> Result<String, String> {
    let bad = || "the signature could not be read".to_string();
    let key = rsa_key(key).ok_or("the built-in key could not be read")?;
    let body = file.strip_prefix("-----BEGIN PGP SIGNED MESSAGE-----").ok_or_else(bad)?;
    let (body, sig) = body.split_once("\n-----BEGIN PGP SIGNATURE-----").ok_or_else(bad)?;
    // Headers, then an empty line, then the text.
    let mut lines = body.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)).skip(1);
    for l in lines.by_ref() { if l.is_empty() { break } if !l.starts_with("Hash:") { return Err(bad()) } }
    let text: Vec<&str> = lines.map(|l| l.strip_prefix("- ").unwrap_or(l).trim_end_matches([' ', '\t'])).collect();
    let signed = text.join("\r\n");
    let raw = armour(&format!("-----BEGIN PGP SIGNATURE-----{sig}")).ok_or_else(bad)?;
    let ok = packets(&raw).ok_or_else(bad)?.into_iter().any(|(t, p)| t == 2 && good(p, signed.as_bytes(), &key) == Some(true));
    if ok { Ok(text.join("\n")) } else { Err("not signed with the expected key".into()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    const REAL: &str = include_str!("../tests/InRelease");
    #[test] fn real_index() { let t = verified(REAL, ARMBIAN).unwrap(); assert!(t.starts_with("Origin: Armbian\n") && t.contains("main/binary-arm64/Packages.gz") && !t.contains("PGP")) }
    #[test] fn changes_are_noticed() {
        assert!(verified(&REAL.replacen("Origin: Armbian", "Origin: Armbiam", 1), ARMBIAN).is_err());
        assert!(verified(&REAL.replacen("-----BEGIN PGP SIGNATURE", " x\n-----BEGIN PGP SIGNATURE", 1), ARMBIAN).is_err());
        assert!(verified(&format!("Origin: Evil\n{REAL}"), ARMBIAN).is_err());
        // Something in front of the first empty line would be shown as signed by a careless reader.
        assert!(verified(&REAL.replacen("Hash: SHA512", "Hash: SHA512\nOrigin: Evil", 1), ARMBIAN).is_err());
    }
    #[test] fn damage_is_an_error_not_a_crash() {
        let mut x = 7u32;
        for _ in 0..60 {
            let mut b = REAL.as_bytes().to_vec();
            for _ in 0..3 { x ^= x << 13; x ^= x >> 17; x ^= x << 5; let n = b.len(); b[n - 1 - x as usize % 1800] = b'A' + (x >> 24) as u8 % 26 }
            let _ = verified(&String::from_utf8(b).unwrap(), ARMBIAN);
        }
        for n in (0..REAL.len()).step_by(997) { assert!(verified(&REAL[..n], ARMBIAN).is_err()) }
    }
}
