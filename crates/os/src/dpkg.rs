// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! The `dpkg` command, with the options people know from Debian.
use crate::record;
use deb::{archive::{walk, Kind}, info, System};
use std::path::{Path, PathBuf};

/// Where the system's files are. Only on other systems, where this is built for testing, can it be somewhere else.
pub fn root() -> PathBuf {
    #[cfg(not(target_os = "linux"))] if let Some(r) = std::env::var_os("AZZROS_ROOT") { return r.into() }
    "/".into()
}
pub fn system() -> System {
    let s = System::new(root(), env!("CARGO_PKG_VERSION"));
    #[cfg(target_os = "linux")] if Path::new(crate::homes::PROGRAMS).is_dir() { return System { shown: Some(crate::homes::PROGRAMS.into()), ..s } }
    s
}

const USAGE: &str = "usage: dpkg -i FILE.deb...    install or update
       dpkg -r PACKAGE...     remove
       dpkg -l                list what is installed
       dpkg -s PACKAGE        describe a package
       dpkg -L PACKAGE        list its files
       dpkg -S PATH           say which package a file belongs to
       dpkg -I FILE.deb       describe a package file
       dpkg -c FILE.deb       list its contents
With --force-depends, missing dependencies are ignored. Packages have to come through the App Store;
--force-bad-verify installs others, for people who develop programs, and needs sudo.";

/// Commands that need root's rights.
pub fn changes(a: &[String]) -> bool { a.iter().find(|x| !x.starts_with("--force-")).is_some_and(|x| matches!(x.as_str(), "-i" | "--install" | "-r" | "--remove" | "-P" | "--purge")) }

/// Held while packages change, so that two commands at once do not undo each other's work.
pub fn lock() -> Option<std::fs::File> {
    use std::os::fd::AsRawFd;
    let f = std::fs::File::create(root().join("run/sigeros-packages.lock")).ok()?;
    unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX) };
    Some(f)
}

/// Whether root is at work, and not an administrator who was let in without a password.
fn is_root() -> bool {
    #[cfg(target_os = "linux")] { crate::session::caller() == 0 }
    #[cfg(not(target_os = "linux"))] { unsafe { libc::geteuid() == 0 } }
}
fn open(p: &Path) -> std::io::Result<std::fs::File> {
    #[cfg(target_os = "linux")] { crate::session::open_for_caller(p) }
    #[cfg(not(target_os = "linux"))] { std::fs::File::open(p) }
}

pub fn main(a: &[String]) -> Result<i32, String> {
    let force = a.iter().any(|x| x == "--force-depends" || x == "--force-all");
    let mut rest = a.iter().map(String::as_str).filter(|x| !x.starts_with("--force-"));
    let Some(what) = rest.next() else { return Err(USAGE.into()) };
    let names: Vec<&str> = rest.collect();
    let s = system();
    let _lock = changes(a).then(lock);
    let any = a.iter().any(|x| x == "--force-bad-verify" || x == "--force-all");
    if any && !is_root() { return Err("--force-bad-verify needs sudo".into()) }
    let need = || if names.is_empty() { Err(USAGE.to_string()) } else { Ok(&names) };
    let mut bad = 0;
    let mut fail = |n: &str, e: String| { eprintln!("dpkg: {n}: {e}"); bad = 1 };
    match what {
        "-i" | "--install" => for f in need()? {
            let from = if any { PathBuf::from(f) } else {
                match open(Path::new(f)).map_err(|e| e.to_string()).and_then(|r| crate::store::Store::system().admit(r)) { Ok(p) => p, Err(e) => { fail(f, e); continue } }
            };
            let old = info(&from).ok().and_then(|(c, _)| s.find(c.name()));
            let scripts = info(&from).is_ok_and(|i| i.1);
            let r = s.install(&from, force);
            if !any { let _ = std::fs::remove_file(&from); }
            match r {
                Ok(c) => {
                    let what = match old { Some(o) => format!("{} {} replaced by {}", c.name(), o.version(), c.version()), None => format!("{} {} installed", c.name(), c.version()) };
                    println!("{what}");
                    record::change(&format!("program {what}{}", if any { ", not checked by the App Store" } else { "" }));
                    if scripts { println!("note: the scripts in this package were not run") }
                    if std::env::var_os("AMR_VOLATILE").is_some() { println!("note: there is no data partition, so it is gone after a restart") }
                }
                Err(e) => fail(f, e.to_string()),
            }
        },
        "-r" | "--remove" | "-P" | "--purge" => for n in need()? { match s.remove(n, force) { Ok(()) => { println!("{n} removed"); record::change(&format!("program {n} removed")) } Err(e) => fail(n, e.to_string()) } },
        "-l" | "--list" => {
            let all = s.installed();
            let w = |f: &dyn Fn(&deb::Control) -> usize| all.iter().map(f).max().unwrap_or(0).max(8);
            let (a, b) = (w(&|c| c.name().len()), w(&|c| c.version().len()));
            for c in all.iter().filter(|c| names.is_empty() || names.iter().any(|n| crate::glob::matches(n.as_bytes(), c.name().as_bytes()))) { println!("ii  {:a$}  {:b$}  {}", c.name(), c.version(), c.summary()) }
        }
        "-s" | "--status" => for n in need()? { match s.find(n) { Some(c) => println!("{}", c.text()), None => fail(n, "not installed".into()) } },
        "-L" | "--listfiles" => for n in need()? { if s.find(n).is_none() { fail(n, "not installed".into()); continue } for f in s.files(n) { println!("/{f}") } },
        "-S" | "--search" => for p in need()? {
            let p = p.trim_start_matches('/');
            let owners: Vec<String> = s.installed().iter().filter(|c| s.files(c.name()).iter().any(|f| f == p)).map(|c| c.name().to_string()).collect();
            if owners.is_empty() { fail(p, "belongs to no package".into()) } else { println!("{}: /{p}", owners.join(", ")) }
        },
        "-I" | "--info" => for f in need()? { match info(Path::new(f)) { Ok((c, _)) => println!("{}", c.text()), Err(e) => fail(f, e.to_string()) } },
        "-c" | "--contents" => for f in need()? {
            let r = walk(Path::new(f), "data", &mut |e, _| { println!("{:04o} {:>10} /{}{}", e.mode, e.size, e.path, match &e.kind { Kind::Link(t) => format!(" -> {t}"), Kind::Hard(t) => format!(" = /{t}"), _ => String::new() }); Ok(()) });
            if let Err(e) = r { fail(f, e.to_string()) }
        },
        _ => return Err(USAGE.into()),
    }
    Ok(bad)
}

#[cfg(test)]
mod tests {
    #[test] fn only_the_first_word_decides_whether_root_is_needed() {
        let c = |s: &str| super::changes(&s.split(' ').map(String::from).collect::<Vec<_>>());
        for s in ["-i a.deb", "--force-bad-verify -i a.deb", "-r a", "--purge a"] { assert!(c(s), "{s}") }
        for s in ["-c a.deb -i", "-I a.deb --remove", "-l", "--force-all"] { assert!(!c(s), "{s}") }
    }
}
