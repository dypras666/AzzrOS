// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! Reads a package: an `ar` archive with a `control` and a `data` part, each a compressed `tar`.
use std::fs::File;
use std::io::{self, BufReader, Read, Write};
use std::path::Path;

pub fn bad(s: impl Into<String>) -> io::Error { io::Error::new(io::ErrorKind::InvalidData, s.into()) }

#[derive(Debug, PartialEq, Clone)]
pub enum Kind { File, Dir, Link(String), Hard(String) }
/// `path` has no leading `./` or `/`, and never `..` in it.
#[derive(Debug, Clone)]
pub struct Entry { pub path: String, pub mode: u32, pub size: u64, pub kind: Kind }

/// Go through one part ("control" or "data") of a package. `f` may read the contents of the entry, or leave them.
pub fn walk(deb: &Path, part: &str, f: &mut dyn FnMut(&Entry, &mut dyn Read) -> io::Result<()>) -> io::Result<()> {
    let mut r = BufReader::with_capacity(1 << 16, File::open(deb)?);
    let mut magic = [0; 8];
    if r.read_exact(&mut magic).is_err() || &magic != b"!<arch>\n" { return Err(bad("this is not a Debian package")) }
    loop {
        let mut h = [0u8; 60];
        r.read_exact(&mut h).map_err(|_| bad(format!("the package has no {part} part")))?;
        let text = |r: std::ops::Range<usize>| std::str::from_utf8(&h[r]).unwrap_or("").trim().trim_end_matches('/').to_string();
        let (name, size) = (text(0..16), text(48..58).parse::<u64>().map_err(|_| bad("the package is damaged"))?);
        if let Some(how) = name.strip_prefix(part).and_then(|n| n.strip_prefix(".tar")) {
            let body = r.take(size);
            return match how {
                "" => tar(body, f),
                ".gz" => tar(Gunzip::new(body)?, f),
                ".xz" => tar(lzma_rust2::XzReader::new(body, true), f),
                ".zst" => tar(ruzstd::decoding::StreamingDecoder::new(body).map_err(|e| bad(e.to_string()))?, f),
                _ => Err(bad(format!("the package is compressed in an unknown way ({how})"))),
            };
        }
        skip(&mut r, size + size % 2)?;
    }
}

fn skip(r: &mut impl Read, n: u64) -> io::Result<()> {
    if io::copy(&mut r.take(n), &mut io::sink())? == n { Ok(()) } else { Err(io::ErrorKind::UnexpectedEof.into()) }
}

fn clean(p: &str) -> io::Result<String> {
    let parts: Vec<&str> = p.split('/').filter(|c| !c.is_empty() && *c != ".").collect();
    if parts.contains(&"..") || p.contains(['\0', '\n']) { return Err(bad(format!("the package has an unsafe path in it: {p:?}"))) }
    Ok(parts.join("/"))
}

fn tar(mut r: impl Read, f: &mut dyn FnMut(&Entry, &mut dyn Read) -> io::Result<()>) -> io::Result<()> {
    let (mut long, mut long_link): (Option<String>, Option<String>) = (None, None);
    loop {
        let mut h = [0u8; 512];
        r.read_exact(&mut h)?;
        // On to the very end, as only there the checksum of what was compressed is compared.
        if h.iter().all(|b| *b == 0) { io::copy(&mut r, &mut io::sink())?; return Ok(()) }
        let sum = h.iter().enumerate().map(|(i, b)| if (148..156).contains(&i) { 32 } else { *b as u64 }).sum::<u64>();
        let text = |r: std::ops::Range<usize>| String::from_utf8_lossy(h[r].split(|b| *b == 0).next().unwrap_or(&[])).to_string();
        let octal = |r: std::ops::Range<usize>| u64::from_str_radix(text(r).trim(), 8).map_err(|_| bad("the package is damaged"));
        if octal(148..156)? != sum { return Err(bad("the package is damaged")) }
        let size = octal(124..136)?;
        let kind = h[156];
        let meta = |r: &mut dyn Read| -> io::Result<String> {
            if size > 1 << 20 { return Err(bad("the package is damaged")) }
            let mut v = vec![0; size as usize];
            r.read_exact(&mut v)?;
            Ok(String::from_utf8_lossy(&v).into_owned())
        };
        let pad = size.next_multiple_of(512) - size;
        match kind {
            b'L' => long = Some(meta(&mut r)?.trim_end_matches('\0').into()),
            b'K' => long_link = Some(meta(&mut r)?.trim_end_matches('\0').into()),
            b'x' => for l in meta(&mut r)?.lines() {
                if let Some((_, p)) = l.split_once(" path=") { long = Some(p.into()) }
                if let Some((_, p)) = l.split_once(" linkpath=") { long_link = Some(p.into()) }
            },
            b'g' => { meta(&mut r)?; }
            _ => {
                let prefix = if &h[257..263] == b"ustar\0" { text(345..500) } else { String::new() };
                let path = clean(&long.take().unwrap_or_else(|| if prefix.is_empty() { text(0..100) } else { format!("{prefix}/{}", text(0..100)) }))?;
                let to = long_link.take().unwrap_or_else(|| text(157..257));
                let kind = match kind { b'0' | 0 | b'7' => Kind::File, b'5' => Kind::Dir, b'2' => Kind::Link(to), b'1' => Kind::Hard(clean(&to)?), _ => return Err(bad(format!("{path} is neither a file, a folder nor a link"))) };
                let mut body = (&mut r).take(size);
                f(&Entry { path, mode: octal(100..108)? as u32 & 0o7777, size, kind }, &mut body)?;
                let left = body.limit();
                skip(&mut r, left)?;
            }
        }
        skip(&mut r, pad)?;
    }
}

/// Write an entry the way `walk` reads it.
pub fn write_entry(w: &mut impl Write, e: &Entry, r: &mut dyn Read) -> io::Result<()> {
    let mut one = |name: &str, link: &str, kind: u8, size: u64, r: &mut dyn Read| -> io::Result<()> {
        let mut h = [0u8; 512];
        let mut put = |at: usize, s: &[u8]| h[at..at + s.len()].copy_from_slice(s);
        put(0, &name.as_bytes()[..name.len().min(100)]);
        put(100, format!("{:07o}\0{:07o}\0{:07o}\0{size:011o}\0{:011o}\0        ", e.mode, 0, 0, 0).as_bytes());
        put(156, &[kind]);
        put(157, &link.as_bytes()[..link.len().min(100)]);
        put(257, b"ustar\x0000");
        let sum: u32 = h.iter().map(|b| *b as u32).sum();
        h[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
        w.write_all(&h)?;
        if io::copy(&mut r.take(size), w)? != size { return Err(io::ErrorKind::UnexpectedEof.into()) }
        w.write_all(&vec![0; (size.next_multiple_of(512) - size) as usize])
    };
    let (kind, link) = match &e.kind { Kind::File => (b'0', ""), Kind::Dir => (b'5', ""), Kind::Link(t) => (b'2', t.as_str()), Kind::Hard(t) => (b'1', t.as_str()) };
    // Names that do not fit come before, as GNU tar does it.
    for (kind, s) in [(b'L', e.path.as_str()), (b'K', link)] { if s.len() > 100 { one("././@LongLink", "", kind, s.len() as u64, &mut s.as_bytes())? } }
    one(&e.path, link, kind, if e.kind == Kind::File { e.size } else { 0 }, r)
}

/// Unpacks a gzip stream as it is read. The checksum at the end is compared.
struct Gunzip<R> { r: R, state: Box<miniz_oxide::inflate::stream::InflateState>, buf: Vec<u8>, at: usize, end: usize, crc: u32, table: [u32; 256], done: bool }

impl<R: Read> Gunzip<R> {
    fn new(mut r: R) -> io::Result<Self> {
        let mut h = [0; 10];
        r.read_exact(&mut h)?;
        if h[..3] != [0x1f, 0x8b, 8] { return Err(bad("the package is damaged")) }
        let mut one = || -> io::Result<u8> { let mut b = [0]; r.read_exact(&mut b)?; Ok(b[0]) };
        if h[3] & 4 != 0 { let n = one()? as u32 | (one()? as u32) << 8; for _ in 0..n { one()?; } }
        for bit in [8, 16] { if h[3] & bit != 0 { while one()? != 0 {} } }
        if h[3] & 2 != 0 { one()?; one()?; }
        let mut table = [0u32; 256];
        for (i, e) in table.iter_mut().enumerate() { *e = (0..8).fold(i as u32, |c, _| if c & 1 == 1 { c >> 1 ^ 0xedb88320 } else { c >> 1 }) }
        Ok(Gunzip { r, state: miniz_oxide::inflate::stream::InflateState::new_boxed(miniz_oxide::DataFormat::Raw), buf: vec![0; 1 << 15], at: 0, end: 0, crc: !0, table, done: false })
    }
}
impl<R: Read> Read for Gunzip<R> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        use miniz_oxide::{inflate::stream::inflate, MZError, MZFlush, MZStatus};
        if self.done || out.is_empty() { return Ok(0) }
        loop {
            if self.at == self.end { (self.at, self.end) = (0, self.r.read(&mut self.buf)?) }
            let last = self.end == 0;
            let s = inflate(&mut self.state, &self.buf[self.at..self.end], out, MZFlush::None);
            self.at += s.bytes_consumed;
            for b in &out[..s.bytes_written] { self.crc = self.crc >> 8 ^ self.table[(self.crc as u8 ^ b) as usize] }
            match s.status {
                Ok(MZStatus::StreamEnd) => {
                    self.done = true;
                    let mut tail = self.buf[self.at..self.end].to_vec();
                    self.r.by_ref().take(8).read_to_end(&mut tail)?;
                    if tail.get(..4) != Some(&(!self.crc).to_le_bytes()) { return Err(bad("the package is damaged")) }
                    return Ok(s.bytes_written);
                }
                Ok(_) | Err(MZError::Buf) if s.bytes_written > 0 => return Ok(s.bytes_written),
                Ok(_) | Err(MZError::Buf) if !last => {}
                _ => return Err(bad("the package is damaged")),
            }
        }
    }
}
