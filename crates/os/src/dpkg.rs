//! The `dpkg` command, with the options people know from Debian.
use deb::{archive::{walk, Kind}, info, System};
use std::path::Path;

pub fn system() -> System {
    let s = System::new("/", env!("CARGO_PKG_VERSION"));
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
Installing and removing needs sudo. With --force-depends, missing dependencies are ignored.";

pub fn main(a: &[String]) -> Result<i32, String> {
    let force = a.iter().any(|x| x == "--force-depends" || x == "--force-all");
    let mut rest = a.iter().map(String::as_str).filter(|x| !x.starts_with("--force-"));
    let Some(what) = rest.next() else { return Err(USAGE.into()) };
    let names: Vec<&str> = rest.collect();
    let s = system();
    #[cfg(target_os = "linux")] if matches!(what, "-i" | "--install" | "-r" | "--remove" | "-P" | "--purge") && unsafe { libc::geteuid() } != 0 { return Err(format!("this needs an administrator: sudo dpkg {what} …")) }
    let need = || if names.is_empty() { Err(USAGE.to_string()) } else { Ok(&names) };
    let mut bad = 0;
    let mut fail = |n: &str, e: String| { eprintln!("dpkg: {n}: {e}"); bad = 1 };
    match what {
        "-i" | "--install" => for f in need()? {
            let old = info(Path::new(f)).ok().and_then(|(c, _)| s.find(c.name()));
            match s.install(Path::new(f), force) {
                Ok(c) => {
                    match old { Some(o) => println!("{} {} replaced by {}", c.name(), o.version(), c.version()), None => println!("{} {} installed", c.name(), c.version()) }
                    if info(Path::new(f)).is_ok_and(|i| i.1) { println!("note: the scripts in this package were not run") }
                    if std::env::var_os("AMR_VOLATILE").is_some() { println!("note: there is no data partition, so it is gone after a restart") }
                }
                Err(e) => fail(f, e.to_string()),
            }
        },
        "-r" | "--remove" | "-P" | "--purge" => for n in need()? { match s.remove(n, force) { Ok(()) => println!("{n} removed"), Err(e) => fail(n, e.to_string()) } },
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
