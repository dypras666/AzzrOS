// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! `log`: who logged in or tried to, and who changed the system. Only administrators can read it.
//!
//! There are two files, so that a flood of wrong passwords cannot push out what was changed. Each starts anew once it
//! is large enough, and the one before it is kept. They are on the data partition, which is closed to all but root.
//! An administrator can become root and change them all the same: they help to find out what happened, but prove nothing
//! against somebody who had the whole computer.
use desktop::app::{civil, now_secs};
use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::Path;

const DIR: &str = "/data/log";
const LOGINS: &str = "logins";
const CHANGES: &str = "changes";
const MOST: u64 = 512 << 10;
/// The same line is written this often within a minute, and the last one says so.
const SAME: usize = 5;
const MORE: &str = " (more of these in the same minute are left out)";
const USAGE: &str = "usage: log [logins | changes] [-n LINES]";

/// Somebody logged in, or did not manage to. `who` is an account, or an address on the network.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn login(who: &str, what: &str) { put(LOGINS, who, what) }
/// Whoever started this tool changed the system.
pub fn change(what: &str) { put(CHANGES, &who(), what) }
#[cfg(target_os = "linux")]
pub fn change_by(who: &str, what: &str) { put(CHANGES, who, what) }

/// The name of whoever started this tool. For root it is what `sudo` left behind, as there is no other way to become root.
pub fn who() -> String {
    #[cfg(target_os = "linux")]
    {
        let n = crate::session::caller();
        if n != 0 { return accounts::Store::system().by_uid(n).map_or_else(|| format!("user {n}"), |u| u.name) }
    }
    std::env::var("SUDO_USER").ok().filter(|n| !n.is_empty()).unwrap_or_else(|| "root".into())
}

/// Nothing is refused because it could not be written down.
fn put(file: &str, who: &str, what: &str) {
    if cfg!(any(test, not(target_os = "linux"))) { return }
    if let Err(e) = add(Path::new(DIR), file, now_secs(), who, what) { eprintln!("log: {DIR}/{file}: {e}") }
}

/// One line stays one line, whatever a name or a file contains.
fn plain(s: &str) -> String { s.chars().take(200).map(|c| if c.is_control() { '?' } else { c }).collect() }
fn older(file: &str) -> String { format!("{file}.old") }

fn add(dir: &Path, file: &str, now: i64, who: &str, what: &str) -> io::Result<()> {
    DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
    // The directory is what is locked, because the files change places.
    let lock = File::open(dir)?;
    if unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX) } != 0 { return Err(io::Error::last_os_error()) }
    let path = dir.join(file);
    if fs::metadata(&path).is_ok_and(|m| m.len() >= MOST) { fs::rename(&path, dir.join(older(file)))? }
    let mut f = OpenOptions::new().read(true).append(true).create(true).mode(0o600).open(&path)?;
    let (y, m, d, h, mi, _) = civil(now);
    let minute = format!("{y}-{m:02}-{d:02} {h:02}:{mi:02}");
    let text = format!("{}  {}", plain(who), plain(what));
    let same = end(&mut f)?.lines().rev().take_while(|l| l.starts_with(&minute))
        .filter(|l| l.split_once(" UTC  ").is_some_and(|(_, t)| t.strip_suffix(MORE).unwrap_or(t) == text)).count();
    if same >= SAME { return Ok(()) }
    f.write_all(format!("{minute}:{:02} UTC  {text}{}\n", now.rem_euclid(60), if same + 1 == SAME { MORE } else { "" }).as_bytes())?;
    f.sync_data()
}

/// The last lines of a file, more than fit into a minute.
fn end(f: &mut File) -> io::Result<String> {
    let size = f.seek(SeekFrom::End(0))?;
    f.seek(SeekFrom::Start(size.saturating_sub(32 << 10)))?;
    let mut b = vec![];
    f.read_to_end(&mut b)?;
    Ok(String::from_utf8_lossy(&b).into_owned())
}

/// Everything in these files, oldest first.
fn read(dir: &Path, files: &[&str]) -> Vec<String> {
    let mut all: Vec<String> = vec![];
    for f in files {
        let one = [older(f), f.to_string()].iter().flat_map(|n| String::from_utf8_lossy(&fs::read(dir.join(n)).unwrap_or_default()).lines().map(String::from).collect::<Vec<_>>()).collect::<Vec<_>>();
        // Merged rather than sorted: should the clock have been put back, each file still tells what came after what.
        let (mut a, mut b) = (std::mem::take(&mut all).into_iter().peekable(), one.into_iter().peekable());
        loop {
            let first = match (a.peek(), b.peek()) { (Some(x), Some(y)) => x.get(..19) <= y.get(..19), (Some(_), None) => true, (None, Some(_)) => false, _ => break };
            all.extend(if first { a.next() } else { b.next() });
        }
    }
    all
}

pub fn main(a: &[String]) -> Result<i32, String> {
    let (mut files, mut n, mut it) = (vec![LOGINS, CHANGES], 50, a.iter());
    while let Some(w) = it.next() {
        match w.as_str() {
            LOGINS => files = vec![LOGINS],
            CHANGES => files = vec![CHANGES],
            "-n" => n = it.next().and_then(|n| n.parse().ok()).ok_or(USAGE)?,
            _ => return Err(USAGE.into()),
        }
    }
    let all = read(Path::new(DIR), &files);
    if all.is_empty() { println!("nothing has been written down yet") }
    for l in &all[all.len().saturating_sub(n)..] { println!("{l}") }
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("sigeros-log-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        d
    }
    const T: i64 = 1_798_225_822; // 2026-12-25 19:10:22

    #[test] fn a_line_says_when_who_and_what() {
        use std::os::unix::fs::PermissionsExt;
        let d = temp("line");
        add(&d, LOGINS, T, "budi", "logged in on the screen").unwrap();
        // Nobody can add a line of their own by way of a name, or colours for the terminal it is read on.
        add(&d, LOGINS, T + 1, "sa\nri", "a\r\x1b[31mb").unwrap();
        assert_eq!(read(&d, &[LOGINS]), ["2026-12-25 19:10:22 UTC  budi  logged in on the screen", "2026-12-25 19:10:23 UTC  sa?ri  a??[31mb"]);
        let mode = |p: PathBuf| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!((mode(d.clone()), mode(d.join(LOGINS))), (0o700, 0o600));
        fs::remove_dir_all(d).unwrap();
    }
    #[test] fn a_flood_leaves_room_for_the_rest() {
        let d = temp("flood");
        for i in 0..38 { add(&d, LOGINS, T + i, "budi", "wrong password").unwrap(); }
        add(&d, LOGINS, T + 37, "sari", "logged in").unwrap();
        let l = read(&d, &[LOGINS]);
        assert_eq!((l.len(), l[3].ends_with("password"), l[4].ends_with(MORE), l[5].ends_with("sari  logged in")), (6, true, true, true));
        // A new minute counts from the start.
        for i in 38..60 { add(&d, LOGINS, T + i, "budi", "wrong password").unwrap(); }
        assert_eq!(read(&d, &[LOGINS]).len(), 11);
        fs::remove_dir_all(d).unwrap();
    }
    #[test] fn it_does_not_grow_for_ever() {
        let d = temp("size");
        add(&d, LOGINS, T, "budi", "first").unwrap();
        for _ in 0..2 {
            let mut f = OpenOptions::new().append(true).open(d.join(LOGINS)).unwrap();
            f.write_all(&b"2026-12-25 19:11:00 UTC  x  filler\n".repeat(16_000)).unwrap();
            add(&d, LOGINS, T + 60, "budi", "next").unwrap();
        }
        assert!(fs::metadata(d.join(LOGINS)).unwrap().len() < 1000 && fs::metadata(d.join(older(LOGINS))).unwrap().len() < 2 * MOST);
        let l = read(&d, &[LOGINS]);
        assert!(!l.iter().any(|l| l.ends_with("first")) && l.last().unwrap().ends_with("next"));
        fs::remove_dir_all(d).unwrap();
    }
    #[test] fn both_files_read_as_one() {
        let d = temp("both");
        assert!(read(&d, &[LOGINS, CHANGES]).is_empty());
        for (f, t, what) in [(LOGINS, 0, "a"), (LOGINS, 5, "c"), (CHANGES, 2, "b"), (CHANGES, 9, "d"), (CHANGES, 1, "e")] { add(&d, f, T + t, "x", what).unwrap() }
        // The last one was written after the clock had been put back.
        assert_eq!(read(&d, &[LOGINS, CHANGES]).iter().map(|l| l.chars().last().unwrap()).collect::<String>(), "abcde");
        fs::remove_dir_all(d).unwrap();
    }
}
