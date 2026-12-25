// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! Downloads that carry on where they stopped: after a lost connection, a stopped program, or a power cut.
use crate::http;
use kpkg::hex;
use kpkg::repo::Package;
use kpkg::sha2::{Digest, Sha256};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::time::Duration;

/// Everything before the last full step is known to have reached the disk; what follows is fetched again.
/// Small enough for a small package to have several, large enough for a large one not to keep a slow card busy.
fn step(size: u64) -> u64 { (size / 64).next_power_of_two().clamp(1 << 16, 1 << 20) }
/// Attempts in a row that bring nothing before giving up. Each waits longer than the one before.
const TRIES: u32 = 8;

pub enum Note<'a> { Bytes(u64), Source(&'a str, u64), Waiting(&'a str, Duration) }

enum Fault { Broken(String), Gone(String), Damaged, Disk(String) }

fn hash_file(f: &mut File, len: u64) -> std::io::Result<Sha256> {
    let (mut h, mut b, mut left) = (Sha256::new(), vec![0; 1 << 17], len);
    f.seek(SeekFrom::Start(0))?;
    while left > 0 { let k = f.read(&mut b[..left.min(1 << 17) as usize])?; if k == 0 { return Err(std::io::ErrorKind::UnexpectedEof.into()) } h.update(&b[..k]); left -= k as u64 }
    Ok(h)
}

/// How much of a download is safely on the disk.
pub fn have(to: &Path, size: u64) -> u64 {
    if fs::metadata(to).is_ok_and(|m| m.len() == size) { return size }
    fs::metadata(to.with_extension("part")).map_or(0, |m| m.len().min(size) / step(size) * step(size))
}

/// One connection. Adds to `n`, the bytes that are in the file.
fn attempt(url: &str, p: &Package, part: &Path, n: &mut u64, note: &dyn Fn(Note)) -> Result<(), Fault> {
    let disk = |e: std::io::Error| Fault::Disk(format!("{}: {e}", part.display()));
    let mut f = OpenOptions::new().create(true).truncate(false).read(true).write(true).open(part).map_err(disk)?;
    let (len, step) = (f.metadata().map_err(disk)?.len(), step(p.size));
    *n = if len == p.size { len } else { len.min(p.size) / step * step };
    let mut hash = hash_file(&mut f, *n).map_err(disk)?;
    if *n < p.size {
        let mut r = http::get_from(url, *n).map_err(|e| if http::gone(&e) { Fault::Gone(e) } else if e.contains("416") { Fault::Damaged } else { Fault::Broken(e) })?;
        if r.from != *n { *n = 0; hash = Sha256::new() }
        f.set_len(*n).map_err(disk)?;
        f.seek(SeekFrom::Start(*n)).map_err(disk)?;
        note(Note::Source(&r.url, *n));
        let mut buf = vec![0; 1 << 17];
        while *n < p.size {
            // Stop at each step, so that what lies before it is on the disk before anything after it is written.
            let room = (step - *n % step).min(p.size - *n).min(buf.len() as u64) as usize;
            let k = r.body.read(&mut buf[..room]).map_err(|e| Fault::Broken(e.to_string()))?;
            if k == 0 { return Err(Fault::Broken("the connection was closed early".into())) }
            f.write_all(&buf[..k]).map_err(disk)?;
            hash.update(&buf[..k]);
            *n += k as u64;
            if *n % step == 0 { f.sync_data().map_err(disk)? }
            note(Note::Bytes(*n));
        }
        f.sync_all().map_err(disk)?;
    }
    if hex(&hash.finalize()) == p.sha256 { Ok(()) } else { Err(Fault::Damaged) }
}

/// Gets the package from any of the servers. The file only appears under its name once it is complete and genuine.
pub fn fetch(servers: &[String], p: &Package, to: &Path, unit: Duration, note: &dyn Fn(Note)) -> Result<(), String> {
    let part = to.with_extension("part");
    if fs::metadata(to).is_ok_and(|m| m.len() == p.size) {
        if File::open(to).and_then(|mut f| hash_file(&mut f, p.size)).is_ok_and(|h| hex(&h.finalize()) == p.sha256) { note(Note::Bytes(p.size)); return Ok(()) }
        let _ = fs::remove_file(to);
    }
    let mut servers = servers.to_vec();
    let (mut i, mut idle, mut damaged, mut n) = (0, 0, 0, 0);
    loop {
        if servers.is_empty() { return Err("no server to download from".into()) }
        i %= servers.len();
        let mut start = have(to, p.size);
        let r = attempt(&format!("{}/{}", servers[i], p.path), p, &part, &mut n, note);
        let why = match r {
            Ok(()) => return fs::rename(&part, to).and_then(|_| File::open(to)?.sync_all()).map_err(|e| format!("{}: {e}", to.display())),
            Err(Fault::Disk(e)) => return Err(e),
            Err(Fault::Gone(e)) => { servers.remove(i); if servers.is_empty() { return Err(e) } continue }
            Err(Fault::Damaged) => {
                // Either an old part went bad, or this server has something else. Start over, but not for ever.
                let _ = fs::remove_file(&part);
                damaged += 1;
                if damaged > servers.len() + 1 { return Err("contents do not match the signed index".into()) }
                start = u64::MAX;
                "contents do not match the signed index, starting over".to_string()
            }
            Err(Fault::Broken(e)) => e,
        };
        i += 1;
        idle = if n > start.saturating_add(step(p.size) / 4) { 0 } else { idle + 1 };
        if idle >= TRIES { return Err(why) }
        let wait = unit * [1, 1, 2, 4, 8, 15, 30, 30][idle as usize % 8];
        note(Note::Waiting(&why, wait));
        std::thread::sleep(wait);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const STEP: u64 = 1 << 17;
    use std::cell::RefCell;
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;
    use std::path::PathBuf;
    use std::sync::{Arc, Mutex};

    /// What the server does with one request.
    #[derive(Clone, Copy)]
    enum Do { Cut(usize), All, Whole, Wrong, Gone }

    /// Serves `data`; each request takes the next instruction. Returns the address and the ranges asked for.
    fn server(data: Vec<u8>, plan: Vec<Do>) -> (String, Arc<Mutex<Vec<u64>>>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let (url, seen) = (format!("http://{}", l.local_addr().unwrap()), Arc::new(Mutex::new(vec![])));
        let log = seen.clone();
        std::thread::spawn(move || for what in plan {
            let (mut s, _) = l.accept().unwrap();
            let mut from = 0;
            for h in BufReader::new(s.try_clone().unwrap()).lines().map_while(Result::ok).take_while(|h| !h.is_empty()) { if let Some(r) = h.strip_prefix("Range: bytes=") { from = r.trim_end_matches('-').parse().unwrap() } }
            log.lock().unwrap().push(from);
            let from = if matches!(what, Do::Whole) { 0 } else { from as usize };
            let mut body = data[from..].to_vec();
            if let Do::Cut(n) = what { body.truncate(n) }
            if let Do::Wrong = what { body[0] ^= 1 }
            if let Do::Gone = what { let _ = s.write_all(b"HTTP/1.0 404 Not Found\r\n\r\n"); continue }
            let head = if from > 0 { format!("HTTP/1.0 206 Partial Content\r\nContent-Range: bytes {from}-{}/{}\r\n\r\n", data.len() - 1, data.len()) } else { "HTTP/1.0 200 OK\r\n\r\n".into() };
            let _ = s.write_all(head.as_bytes()).and_then(|_| s.write_all(&body));
        });
        (url, seen)
    }
    fn setup(name: &str) -> (Vec<u8>, Package, PathBuf) {
        let data: Vec<u8> = (0..5_000_000u32).map(|i| (i.wrapping_mul(2654435761) >> 13) as u8).collect();
        let d = std::env::temp_dir().join(format!("sigeros-fetch-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        let p = Package { release: "1".into(), package: "1".into(), path: "pool/x".into(), size: data.len() as u64, sha256: hex(&Sha256::digest(&data)) };
        (data, p, d.join("x.deb"))
    }
    fn run(url: &[String], p: &Package, to: &Path) -> Result<(), String> { fetch(url, p, to, Duration::from_millis(1), &|_| {}) }

    #[test] fn carries_on_after_lost_connections() {
        let (data, p, to) = setup("cut");
        assert_eq!(step(p.size), STEP);
        let (url, seen) = server(data.clone(), vec![Do::Cut(1_500_000), Do::Cut(0), Do::Cut(2_200_000), Do::All]);
        let waits = RefCell::new(0);
        fetch(&[url], &p, &to, Duration::from_millis(1), &|n| if let Note::Waiting(..) = n { *waits.borrow_mut() += 1 }).unwrap();
        assert_eq!(fs::read(&to).unwrap(), data);
        assert_eq!(*seen.lock().unwrap(), [0, 11 * STEP, 11 * STEP, 27 * STEP]);
        assert_eq!(*waits.borrow(), 3);
    }
    #[test] fn carries_on_after_a_restart() {
        let (data, p, to) = setup("restart");
        // A power cut can leave rubbish after the last full step.
        fs::write(to.with_extension("part"), [&data[..2 * STEP as usize], &[0; 5000]].concat()).unwrap();
        assert_eq!(have(&to, p.size), 2 * STEP);
        let (url, seen) = server(data.clone(), vec![Do::All]);
        run(&[url.clone()], &p, &to).unwrap();
        assert_eq!((fs::read(&to).unwrap() == data, seen.lock().unwrap().clone()), (true, vec![2 * STEP]));
        // Complete: nothing is asked of the server any more.
        run(&[url], &p, &to).unwrap();
        assert_eq!(seen.lock().unwrap().len(), 1);
    }
    #[test] fn a_server_that_cannot_continue_sends_it_all() {
        let (data, p, to) = setup("whole");
        fs::write(to.with_extension("part"), &data[..3 * STEP as usize]).unwrap();
        let (url, _) = server(data.clone(), vec![Do::Whole]);
        run(&[url], &p, &to).unwrap();
        assert_eq!(fs::read(&to).unwrap(), data);
    }
    #[test] fn a_damaged_part_is_dropped() {
        let (data, p, to) = setup("damaged");
        fs::write(to.with_extension("part"), vec![7; 3 * STEP as usize]).unwrap();
        let (url, seen) = server(data.clone(), vec![Do::All, Do::All]);
        run(&[url], &p, &to).unwrap();
        assert_eq!((fs::read(&to).unwrap() == data, seen.lock().unwrap().clone()), (true, vec![3 * STEP, 0]));
    }
    #[test] fn false_contents_never_get_the_name() {
        let (data, p, to) = setup("false");
        let (url, _) = server(data, vec![Do::Wrong; 4]);
        assert!(run(&[url], &p, &to).unwrap_err().contains("signed index"));
        assert!(!to.exists());
    }
    #[test] fn the_next_server_takes_over() {
        let (data, p, to) = setup("next");
        let ((a, _), (b, seen)) = (server(data.clone(), vec![Do::Cut(1_200_000), Do::Gone]), server(data.clone(), vec![Do::Cut(1_100_000), Do::All]));
        run(&[a, b], &p, &to).unwrap();
        assert_eq!((fs::read(&to).unwrap() == data, seen.lock().unwrap().clone()), (true, vec![9 * STEP, 17 * STEP]));
        let (gone, _) = server(vec![], vec![Do::Gone]);
        fs::remove_file(&to).unwrap();
        assert!(http::gone(&run(&[gone], &p, &to).unwrap_err()));
    }
    #[test] fn step_sizes() { assert_eq!([0, 700_000, 5_000_000, 90_000_000, 1 << 40].map(step), [1 << 16, 1 << 16, 1 << 17, 1 << 20, 1 << 20]) }
    #[test] fn gives_up_in_the_end() {
        let (_, p, to) = setup("off");
        assert!(run(&["http://127.0.0.1:9".into()], &p, &to).is_err());
    }
}
