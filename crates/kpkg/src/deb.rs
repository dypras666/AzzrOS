// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! Reads a Debian package: an `ar` archive holding a compressed `tar`.
use std::io::{self, Read};

fn bad(s: &str) -> io::Error { io::Error::new(io::ErrorKind::InvalidData, s.to_string()) }

/// Calls `want` with each regular file's path; answering true gets its contents delivered to `take`.
pub fn files(mut deb: impl Read, want: &mut dyn FnMut(&str) -> bool, take: &mut dyn FnMut(&str, Vec<u8>)) -> io::Result<()> {
    let mut magic = [0; 8];
    deb.read_exact(&mut magic)?;
    if &magic != b"!<arch>\n" { return Err(bad("not a Debian package")) }
    loop {
        let mut h = [0u8; 60];
        deb.read_exact(&mut h)?;
        let text = |r: std::ops::Range<usize>| std::str::from_utf8(&h[r]).unwrap_or("").trim().trim_end_matches('/').to_string();
        let (name, size) = (text(0..16), text(48..58).parse::<u64>().map_err(|_| bad("damaged package"))?);
        if name == "data.tar.xz" { return tar(lzma_rust2::XzReader::new(io::BufReader::new(deb.take(size)), true), want, take) }
        if name.starts_with("data.tar") { return Err(bad("this package is compressed in an unknown way")) }
        io::copy(&mut (&mut deb).take(size + size % 2), &mut io::sink())?;
    }
}

fn tar(mut r: impl Read, want: &mut dyn FnMut(&str) -> bool, take: &mut dyn FnMut(&str, Vec<u8>)) -> io::Result<()> {
    let mut long: Option<String> = None;
    loop {
        let mut h = [0u8; 512];
        r.read_exact(&mut h)?;
        if h.iter().all(|b| *b == 0) { return Ok(()) }
        let text = |r: std::ops::Range<usize>| String::from_utf8_lossy(h[r].split(|b| *b == 0).next().unwrap_or(&[])).trim().to_string();
        let size = u64::from_str_radix(&text(124..136), 8).map_err(|_| bad("damaged archive"))?;
        let kind = h[156];
        let pad = size.next_multiple_of(512) - size;
        let mut get = |max: u64| -> io::Result<Vec<u8>> {
            if size > max { return Err(bad("a file in the package is too large")) }
            let mut v = vec![0; size as usize];
            r.read_exact(&mut v)?;
            Ok(v)
        };
        match kind {
            b'L' => long = Some(String::from_utf8_lossy(&get(1 << 16)?).trim_end_matches('\0').to_string()),
            // The only attribute of interest in an extended header is a long name.
            b'x' => if let Some(p) = String::from_utf8_lossy(&get(1 << 20)?).lines().find_map(|l| Some(l.split_once(" path=")?.1.to_string())) { long = Some(p) },
            _ => {
                let prefix = if &h[257..263] == b"ustar\0" { text(345..500) } else { String::new() };
                let name = long.take().unwrap_or_else(|| if prefix.is_empty() { text(0..100) } else { format!("{prefix}/{}", text(0..100)) });
                let name = name.trim_start_matches("./");
                if matches!(kind, b'0' | 0) && want(name) { take(name, get(256 << 20)?) } else { io::copy(&mut (&mut r).take(size), &mut io::sink())?; }
            }
        }
        io::copy(&mut (&mut r).take(pad), &mut io::sink())?;
    }
}
