//! Fetching over plain HTTP. Whoever needs the contents to be genuine has to check them.
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

pub struct Reply { pub body: BufReader<TcpStream>, pub len: Option<u64>, pub url: String }

pub fn get(url: &str) -> Result<Reply, String> {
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
        write!(s, "GET {path} HTTP/1.0\r\nHost: {host}\r\nUser-Agent: wget\r\nConnection: close\r\n\r\n").map_err(|e| e.to_string())?;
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
        if code != 200 { return Err(format!("server said {code}")) }
        return Ok(Reply { len: field("content-length").and_then(|l| l.parse().ok()), body: r, url });
    }
    Err("too many redirects".into())
}
