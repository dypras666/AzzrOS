// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! What the boot program and the running system tell each other about updates.
//!
//! The file /boot/state on the data partition has two lines of fixed length: what to start, then what worked before
//! it. The boot program changes only the first four letters of a line, in place, so the file system never has to
//! move anything. It is never replaced by an update itself, so this format can only grow: unknown fields are skipped.
#![no_std]
extern crate alloc;
use alloc::{format, string::String, vec::Vec};

pub const LINE: usize = 256;

pub fn crc32(d: &[u8]) -> u32 {
    let mut t = [0u32; 256];
    for (i, e) in t.iter_mut().enumerate() { *e = (0..8).fold(i as u32, |c, _| if c & 1 == 1 { c >> 1 ^ 0xedb88320 } else { c >> 1 }) }
    !d.iter().fold(!0, |c, b| c >> 8 ^ t[(c as u8 ^ b) as usize])
}

/// A file's length and checksum.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sum { pub len: usize, pub crc: u32 }
impl Sum { pub fn of(d: &[u8]) -> Sum { Sum { len: d.len(), crc: crc32(d) } } }

#[derive(Clone, Debug, PartialEq)]
pub struct Kernel { pub release: String, pub kernel: Sum, pub drivers: Sum }
impl Kernel { pub fn files(&self) -> [String; 2] { [format!("kernel-{}", self.release), format!("drivers-{}", self.release)] } }

/// Everything of ours: an archive that follows the one in the image and replaces its files.
#[derive(Clone, Debug, PartialEq)]
pub struct System { pub version: String, pub build: u64, pub sum: Sum }
impl System { pub fn file(&self) -> String { format!("system-{}-{}", self.version, self.build) } }

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mark {
    /// Installed, never started.
    New,
    /// Started, and has not yet reported that it works.
    Try,
    Good,
    /// Started and never reported back, or damaged.
    Bad,
}
impl Mark {
    pub fn text(self) -> &'static str { match self { Mark::New => "new ", Mark::Try => "try ", Mark::Good => "good", Mark::Bad => "bad " } }
}

/// One line. A part that is absent comes from the image.
#[derive(Clone, Debug, PartialEq)]
pub struct Slot { pub mark: Mark, pub kernel: Option<Kernel>, pub system: Option<System> }

impl Slot {
    /// None if the parts do not fit; the caller has checked that names are plain words.
    pub fn line(s: Option<&Slot>) -> Option<String> {
        let t = match s {
            None => "none".into(),
            Some(s) => {
                let mut t = String::new();
                if let Some(k) = &s.kernel { t += &format!(" kernel={}:{}:{:08x}:{}:{:08x}", k.release, k.kernel.len, k.kernel.crc, k.drivers.len, k.drivers.crc) }
                if let Some(y) = &s.system { t += &format!(" system={}:{}:{}:{:08x}", y.version, y.build, y.sum.len, y.sum.crc) }
                // The mark is left out of the checksum, because it changes in place.
                format!("{} {:08x}{t}", s.mark.text(), crc32(t.as_bytes()))
            }
        };
        (t.len() < LINE).then(|| format!("{t:<w$}\n", w = LINE - 1))
    }
    pub fn parse(l: &str) -> Option<Slot> {
        let l = l.trim_end();
        let mark = [Mark::New, Mark::Try, Mark::Good, Mark::Bad].into_iter().find(|m| l.get(..4) == Some(m.text()))?;
        let (sum, rest) = (l.get(4..)?.strip_prefix(' ')?.get(..8)?, l.get(13..)?);
        if u32::from_str_radix(sum, 16).ok()? != crc32(rest.as_bytes()) { return None }
        let mut s = Slot { mark, kernel: None, system: None };
        for w in rest.split_whitespace() {
            let (k, v) = w.split_once('=')?;
            let f: Vec<&str> = v.split(':').collect();
            let sum = |i: usize| Some(Sum { len: f.get(i)?.parse().ok()?, crc: u32::from_str_radix(f.get(i + 1)?, 16).ok()? });
            let name = f.first().filter(|n| plain(n))?;
            match k {
                "kernel" => s.kernel = Some(Kernel { release: String::from(*name), kernel: sum(1)?, drivers: sum(3)? }),
                "system" => s.system = Some(System { version: String::from(*name), build: f.get(1)?.parse().ok()?, sum: sum(2)? }),
                _ => {}
            }
        }
        Some(s)
    }
    /// Both lines of the file; anything unreadable counts as absent.
    pub fn both(file: &[u8]) -> [Option<Slot>; 2] {
        let one = |i: usize| Slot::parse(core::str::from_utf8(file.get(i * LINE..(i + 1) * LINE)?).ok()?);
        [one(0), one(1)]
    }
}

/// Whether this can be part of a file name and of a line.
pub fn plain(s: &str) -> bool { !s.is_empty() && s.len() <= 60 && !s.starts_with('.') && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"-._".contains(&b)) }

#[cfg(test)]
mod tests {
    use super::*;
    fn full(mark: Mark) -> Slot {
        let s = |n| Sum { len: 256 << 20, crc: n };
        Slot { mark, kernel: Some(Kernel { release: "9".repeat(60), kernel: s(1), drivers: s(u32::MAX) }), system: Some(System { version: "1".repeat(20), build: 4102444800, sum: s(7) }) }
    }
    #[test] fn crc() { assert_eq!(crc32(b"123456789"), 0xcbf43926) }
    #[test] fn round_trip() {
        for m in [Mark::New, Mark::Try, Mark::Good, Mark::Bad] {
            for s in [full(m), Slot { kernel: None, ..full(m) }, Slot { system: None, ..full(m) }, Slot { mark: m, kernel: None, system: None }] {
                let l = Slot::line(Some(&s)).unwrap();
                assert_eq!(l.len(), LINE);
                assert_eq!(Slot::parse(&l), Some(s));
            }
        }
        assert_eq!(Slot::parse(&Slot::line(None).unwrap()), None);
    }
    #[test] fn marks_change_in_place() {
        let mut l = Slot::line(Some(&full(Mark::New))).unwrap().into_bytes();
        l[..4].copy_from_slice(Mark::Try.text().as_bytes());
        assert_eq!(Slot::both(&l), [Some(full(Mark::Try)), None]);
    }
    #[test] fn damage_is_noticed() {
        let l = Slot::line(Some(&full(Mark::Good))).unwrap();
        for i in 0..l.trim_end().len() {
            let mut b = l.clone().into_bytes();
            b[i] ^= 1;
            let got = Slot::both(&b)[0].clone();
            assert!(got.is_none(), "letter {i}");
        }
        for n in 0..LINE { assert_eq!(Slot::both(&l.as_bytes()[..n])[0], None) }
        assert_eq!(Slot::parse("good 00000000 kernel=../../x:1:0:1:0"), None);
    }
    #[test] fn newer_fields_are_skipped() {
        let t = " later=1:2 system=0.3.0:5:6:00000007";
        let s = Slot::parse(&format!("good {:08x}{t}", crc32(t.as_bytes()))).unwrap();
        assert_eq!(s.system.unwrap().version, "0.3.0");
    }
}
