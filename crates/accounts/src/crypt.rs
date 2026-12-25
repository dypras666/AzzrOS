// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! Password hashes in the "$6$" format (SHA-512 crypt), as other Linux systems keep them in /etc/shadow.
use sha2::{Digest, Sha512};

const SET: &[u8; 64] = b"./0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
/// Many more than the default 5000, which is too quick to guess against today.
const ROUNDS: u32 = if cfg!(test) { 2000 } else { 100_000 };

fn sha(parts: &[&[u8]]) -> [u8; 64] { let mut h = Sha512::new(); for p in parts { h.update(p) } h.finalize().into() }
fn stretch(d: &[u8; 64], n: usize) -> Vec<u8> { d.iter().copied().cycle().take(n).collect() }

fn digest(key: &[u8], salt: &[u8], rounds: u32) -> [u8; 64] {
    let b = sha(&[key, salt, key]);
    let mut h = Sha512::new();
    for p in [key, salt, &stretch(&b, key.len())] { h.update(p) }
    let mut n = key.len();
    while n > 0 { if n & 1 == 1 { h.update(b) } else { h.update(key) } n >>= 1 }
    let mut a: [u8; 64] = h.finalize().into();
    let p = stretch(&sha(&vec![key; key.len()]), key.len());
    let s = stretch(&sha(&vec![salt; 16 + a[0] as usize]), salt.len());
    for i in 0..rounds {
        let odd = i & 1 == 1;
        a = sha(&[if odd { &p } else { &a }, if i % 3 != 0 { &s } else { &[] }, if i % 7 != 0 { &p } else { &[] }, if odd { &a } else { &p }]);
    }
    a
}

fn encode(d: &[u8; 64]) -> String {
    let mut out = String::with_capacity(86);
    let mut put = |v: u32, n: u32| for i in 0..n { out.push(SET[(v >> (6 * i) & 63) as usize] as char) };
    let (mut a, mut b, mut c) = (0, 21, 42);
    for _ in 0..21 {
        put((d[a] as u32) << 16 | (d[b] as u32) << 8 | d[c] as u32, 4);
        (a, b, c) = (b + 1, c + 1, a + 1);
    }
    put(d[63] as u32, 2);
    out
}

pub fn hash(password: &str, noise: [u8; 16]) -> String {
    let salt: String = noise.iter().map(|b| SET[(b & 63) as usize] as char).collect();
    format!("$6$rounds={ROUNDS}${salt}${}", encode(&digest(password.as_bytes(), salt.as_bytes(), ROUNDS)))
}

/// Whether `password` belongs to `stored`. Locked entries ("*", "!…") match nothing.
pub fn verify(password: &str, stored: &str) -> bool {
    let Some(rest) = stored.strip_prefix("$6$") else { return false };
    let (rounds, rest) = match rest.strip_prefix("rounds=") {
        Some(r) => match r.split_once('$').and_then(|(n, r)| Some((n.parse::<u32>().ok()?, r))) { Some((n, r)) => (n.clamp(1000, 999_999_999), r), None => return false },
        None => (5000, rest),
    };
    let Some((salt, want)) = rest.split_once('$') else { return false };
    let salt = &salt.as_bytes()[..salt.len().min(16)];
    let got = encode(&digest(password.as_bytes(), salt, rounds));
    // Look at every character, so that the time taken says nothing about where they differ.
    got.len() == want.len() && got.bytes().zip(want.bytes()).fold(0, |d, (a, b)| d | (a ^ b)) == 0
}

#[cfg(test)]
mod tests {
    use super::*;
    /// All but the second, which is from the description of the format, are from `openssl passwd -6`.
    #[test] fn known_answers() {
        for (pass, stored) in [
            ("Hello world!", "$6$saltstring$svn8UoSVapNtMuq1ukKS4tPQd8iKwSMHWjl/O817G3uBnIFNjnQJuesI68u4OTLiBFdcbYEdFCoEOfaS35inz1"),
            ("Hello world!", "$6$rounds=10000$saltstringsaltst$OW1/O6BYHV6BcXZu8QVeXbDWra3Oeqh0sbHbbMCVNSnCM/UrjmM0Dp8vOuZeHBy/YTBmSK6H9qs/y3RnOaw5v."),
            ("rahasia", "$6$AbCd./12$Dis42i2J578LPn3Wz0VkuU87qoUmmh4x99Wwr1BvONa8VLMWUfU1qEN3nyfwUSvV8VaqQKx6ccMsgpPsy7SHa/"),
            ("naïve ünïcode", "$6$AbCd./12$y9g4TZP43hmYd1hyCuQTrOZ1M4bmmgvBlY2vEgd2WLLGxpwQD2syvzQZfFrnbZQxYipYe7ycs8OOm9dYi/YLD0"),
            ("kata sandi yang lebih panjang daripada enam puluh empat huruf, untuk memastikan semuanya ikut", "$6$AbCd./12$awDd.wvTES7K/Vrxi1HaE5cMC6MoBWDuaikbBAKaE1EYsFO8UxR/3rZjXzFAMLEsKeH2E9DNEAYSVrJFANPuC."),
        ] {
            let (head, _) = stored.rsplit_once('$').unwrap();
            let rounds = head.split_once("rounds=").map_or(5000, |r| r.1.split('$').next().unwrap().parse().unwrap());
            assert_eq!(format!("{head}${}", encode(&digest(pass.as_bytes(), head.rsplit('$').next().unwrap().as_bytes(), rounds))), stored);
            assert!(verify(pass, stored) && !verify("hello world!", stored));
        }
    }
    #[test] fn round_trip() {
        for p in ["rahasia", "", "kata sandi yang lebih panjang daripada enam puluh empat huruf, untuk memastikan semuanya ikut", "naïve ünïcode"] {
            let h = hash(p, [7; 16]);
            assert!(h.starts_with("$6$rounds=2000$") && verify(p, &h) && !verify("x", &h));
            assert_ne!(h, hash(p, [8; 16]));
        }
        for bad in ["", "*", "!", "x", "$6$", "$6$rounds=x$a$b", "$1$abc$def"] { assert!(!verify("", bad), "{bad}") }
    }
}
