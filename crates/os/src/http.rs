// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! Fetching over plain HTTP. Whoever needs the contents to be genuine has to check them.
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

/// `from`: where in the file the body starts.
pub struct Reply { pub body: BufReader<TcpStream>, pub len: Option<u64>, pub url: String, pub from: u64 }

/// Whether an error from here means that the server no longer has the file.
pub fn gone(e: &str) -> bool { e.starts_with("server said 404") || e.starts_with("server said 410") }

pub fn get(url: &str) -> Result<Reply, String> { get_from(url, 0) }

/// Asks for the part of a file after the first `from` bytes. Servers may send all of it instead; see `Reply::from`.
pub fn get_from(url: &str, from: u64) -> Result<Reply, String> {
    let mut url = url.to_string();
    for _ in 0..5 {
        if url.starts_with("https://") { return Err("https is not supported yet, only http".into()) }
        let r = url.strip_prefix("http://").unwrap_or(&url).to_string();
        let (host, path) = r.split_once('/').map_or((r.as_str(), "/".to_string()), |(h, p)| (h, format!("/{p}")));
        let addr = if host.contains(':') { host.to_string() } else { format!("{host}:80") };
        let mut last = format!("{addr}: no address found");
        let mut conn = None;
        for a in addr.to_socket_addrs().map_err(|e| format!("{addr}: {e}"))? {
            match TcpStream::connect_timeout(&a, Duration::from_secs(10)) { Ok(s) => { conn = Some(s); break } Err(e) => last = format!("{addr}: {e}") }
        }
        let mut s = conn.ok_or(last)?;
        let _ = s.set_read_timeout(Some(Duration::from_secs(30)));
        let range = if from > 0 { format!("Range: bytes={from}-\r\n") } else { String::new() };
        write!(s, "GET {path} HTTP/1.0\r\nHost: {host}\r\nUser-Agent: wget\r\n{range}Connection: close\r\n\r\n").map_err(|e| e.to_string())?;
        let mut r = BufReader::with_capacity(1 << 16, s);
        let mut head = vec![];
        loop {
            let mut l = String::new();
            if (&mut r).take(16384).read_line(&mut l).map_err(|e| e.to_string())? == 0 || l.trim().is_empty() { break }
            head.push(l.trim().to_string());
            if head.len() > 200 { return Err("bad answer".into()) }
        }
        let code: u32 = head.first().and_then(|l| l.split(' ').nth(1)?.parse().ok()).ok_or("bad answer")?;
        let field = |k: &str| head.iter().find_map(|l| l.split_once(':').filter(|(n, _)| n.eq_ignore_ascii_case(k)).map(|(_, v)| v.trim().to_string()));
        if (300..400).contains(&code) { url = field("location").ok_or("redirect without a target")?; if url.starts_with('/') { url = format!("http://{host}{url}") } continue }
        let from = match code {
            200 => 0,
            206 => field("content-range").and_then(|r| r.strip_prefix("bytes ")?.split('-').next()?.trim().parse().ok()).filter(|n| *n == from).ok_or("the server sent another part than asked for")?,
            _ => return Err(format!("server said {code}")),
        };
        return Ok(Reply { from, len: field("content-length").and_then(|l| l.parse().ok()), body: r, url });
    }
    Err("too many redirects".into())
}
