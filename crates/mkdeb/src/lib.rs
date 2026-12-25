// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! Builds a Debian package: an `ar` archive of `debian-binary`, `control.tar.gz` and `data.tar.gz`.
use std::collections::BTreeSet;

pub enum What { File(Vec<u8>), Link(String) }
pub struct Item { pub path: String, pub mode: u32, pub what: What }

fn header(name: &str, mode: u32, size: usize, kind: u8, link: &str, time: u64) -> Vec<u8> {
    let mut h = vec![0u8; 512];
    let mut put = |at: usize, s: &[u8]| h[at..at + s.len()].copy_from_slice(s);
    // A name too long for its field is split at a slash, as the ustar format wants it.
    let (prefix, name) = if name.len() <= 100 { ("", name) } else {
        let at = name.match_indices('/').map(|m| m.0).find(|i| name.len() - i - 1 <= 100 && *i <= 155).unwrap_or_else(|| panic!("the path {name} is too long"));
        (&name[..at], &name[at + 1..])
    };
    put(0, name.as_bytes());
    put(100, format!("{mode:07o}\0{:07o}\0{:07o}\0{size:011o}\0{time:011o}\0        ", 0, 0).as_bytes());
    put(156, &[kind]);
    put(157, link.as_bytes());
    put(257, b"ustar\x0000root");
    put(297, b"root");
    put(345, prefix.as_bytes());
    let sum: u32 = h.iter().map(|b| *b as u32).sum();
    h[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
    h
}

fn tar(items: &[Item], time: u64) -> Vec<u8> {
    let mut out = header("./", 0o755, 0, b'5', "", time);
    let mut dirs = BTreeSet::new();
    for i in items {
        for (n, _) in i.path.match_indices('/') { if dirs.insert(&i.path[..n]) { out.extend(header(&format!("./{}/", &i.path[..n]), 0o755, 0, b'5', "", time)) } }
        let name = format!("./{}", i.path);
        match &i.what {
            What::Link(to) => out.extend(header(&name, 0o777, 0, b'2', to, time)),
            What::File(d) => { out.extend(header(&name, i.mode, d.len(), b'0', "", time)); out.extend(d); out.resize(out.len().next_multiple_of(512), 0) }
        }
    }
    out.resize((out.len() + 1024).next_multiple_of(10240), 0);
    out
}

pub fn gzip(d: &[u8]) -> Vec<u8> {
    let mut out = vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 2, 255];
    out.extend(miniz_oxide::deflate::compress_to_vec(d, 9));
    let crc = !d.iter().fold(!0u32, |c, b| (0..8).fold(c ^ *b as u32, |c, _| if c & 1 == 1 { c >> 1 ^ 0xedb88320 } else { c >> 1 }));
    out.extend(crc.to_le_bytes());
    out.extend((d.len() as u32).to_le_bytes());
    out
}

/// `control` is the text of the control file; `Installed-Size` is added to it. `time` goes into every date,
/// so that the same input always gives the same package.
pub fn build(control: &str, mut items: Vec<Item>, time: u64) -> Vec<u8> {
    items.sort_by(|a, b| a.path.cmp(&b.path));
    let kb: usize = items.iter().map(|i| match &i.what { What::File(d) => d.len().div_ceil(1024), _ => 1 }).sum();
    let at = control.find("\nDescription:").map_or(control.len(), |i| i + 1);
    let control = format!("{}Installed-Size: {kb}\n{}\n", &control[..at], control[at..].trim_end());
    let parts = [("debian-binary", b"2.0\n".to_vec()), ("control.tar.gz", gzip(&tar(&[Item { path: "control".into(), mode: 0o644, what: What::File(control.into()) }], time))), ("data.tar.gz", gzip(&tar(&items, time)))];
    let mut out = b"!<arch>\n".to_vec();
    for (n, d) in parts {
        out.extend(format!("{n:<16}{time:<12}{:<6}{:<6}{:<8}{:<10}`\n", 0, 0, 100644, d.len()).as_bytes());
        out.extend(&d);
        if d.len() % 2 == 1 { out.push(b'\n') }
    }
    out
}
