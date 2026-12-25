// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! The command-line tools. Each takes its arguments and returns an exit code.
use crate::sh::Shell;
use desktop::app::{civil, human, now_secs};
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, IsTerminal, Read, Write};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

pub const NAMES: &[&str] = &["sh", "ls", "cat", "cp", "mv", "rm", "mkdir", "rmdir", "touch", "ln", "echo", "printf", "pwd", "grep", "head", "tail", "wc", "sort", "uniq", "find", "du", "df", "ps", "kill",
    "free", "uname", "date", "uptime", "sleep", "clear", "hexdump", "chmod", "env", "true", "false", "sync", "dmesg", "lsmod", "ip", "ping", "wget", "smb", "remote", "update", "kernel", "dpkg", "store", "reboot", "poweroff", "help",
    "login", "log", "id", "whoami", "passwd", "su", "sudo", "useradd", "userdel", "usermod", "chkpwd"];

type R = Result<i32, String>;
/// Elsewhere these tools only ever work on a directory made for a test.
fn privileged() -> bool { cfg!(not(target_os = "linux")) || unsafe { libc::geteuid() } == 0 }
/// Looking at something needs no more rights than the caller has.
fn only_with_rights(changes: bool) { #[cfg(target_os = "linux")] if !changes { crate::session::give_up_root() } let _ = changes; }
fn ctx<T>(r: io::Result<T>, what: impl AsRef<Path>) -> Result<T, String> { r.map_err(|e| format!("{}: {e}", what.as_ref().display())) }

/// Split "-la file" into flag letters and the rest; "--" ends the flags.
fn flags(a: &[String]) -> (String, Vec<&str>) {
    let (mut f, mut rest, mut on) = (String::new(), vec![], true);
    for s in a { if on && s == "--" { on = false } else if on && s.len() > 1 && s.starts_with('-') { f.push_str(&s[1..]) } else { rest.push(s.as_str()) } }
    (f, rest)
}
fn known(f: &str, ok: &str) -> Result<(), String> { match f.chars().find(|c| !ok.contains(*c)) { Some(c) => Err(format!("unknown option -{c}")), None => Ok(()) } }
fn inputs(files: &[&str]) -> Result<Vec<(String, Box<dyn Read>)>, String> {
    if files.is_empty() { return Ok(vec![("-".into(), Box::new(io::stdin()))]) }
    files.iter().map(|f| Ok((f.to_string(), if *f == "-" { Box::new(io::stdin()) as Box<dyn Read> } else { Box::new(ctx(File::open(f), f)?) }))).collect()
}

pub fn run(name: &str, a: &[String]) -> i32 {
    // Stop quietly when the reader of a pipe goes away, instead of panicking in println!.
    unsafe { libc::signal(libc::SIGPIPE, libc::SIG_DFL); }
    // Every tool is the same file; the name is what tells them apart in a process list.
    #[cfg(target_os = "linux")]
    if let Ok(n) = std::ffi::CString::new(name) { unsafe { libc::prctl(libc::PR_SET_NAME, n.as_ptr()); } }
    let r = match name {
        "desktop" => desktop(),
        "kernel" => crate::update::kernel_main(a),
        "update" => crate::update::main(a),
        "dpkg" if crate::dpkg::changes(a) && !privileged() => Err(accounts::Error::NotAllowed.to_string()),
        "dpkg" => { only_with_rights(crate::dpkg::changes(a)); with_images(crate::dpkg::changes(a), crate::dpkg::main(a)) }
        "store" if crate::store::changes(a) && !privileged() => Err(accounts::Error::NotAllowed.to_string()),
        "store" => { only_with_rights(crate::store::changes(a)); with_images(crate::store::changes(a), crate::store::main(a)) }
        "log" if !privileged() => Err(accounts::Error::NotAllowed.to_string()),
        "log" => crate::record::main(a),
        #[cfg(target_os = "linux")] "netd" => Ok(crate::net::run()),
        #[cfg(target_os = "linux")] "inputd" => desktop::linux::inputd().map(|_| 0).map_err(|e| e.to_string()),
        #[cfg(target_os = "linux")] "smbd" => Ok(crate::smbd::run()),
        #[cfg(target_os = "linux")] "vncd" => Ok(crate::vncd::run()),
        "remote" => Ok(net::remote::main()),
        #[cfg(target_os = "linux")] "smb" => crate::smb::run(a),
        _ => tool(name, a),
    };
    let _ = io::stdout().flush();
    r.unwrap_or_else(|e| { eprintln!("{name}: {e}"); 1 })
}

/// Packages may have changed: large ones bring images that have to be mounted, or let go of.
fn with_images(changed: bool, r: R) -> R {
    let wrong = if changed { crate::images::sync() } else { vec![] };
    for e in &wrong { eprintln!("{e}") }
    r.map(|c| if wrong.is_empty() { c } else { c.max(1) })
}

fn desktop() -> R {
    #[cfg(target_os = "linux")] { crate::session::nobody_present(); desktop::linux::run(std::sync::Arc::new(crate::session::Host)).map_err(|e| e.to_string())?; }
    Err("no display".into())
}

fn tool(name: &str, a: &[String]) -> R {
    #[cfg(target_os = "linux")] if let Some(r) = crate::session::tool(name, a) { return r }
    let (f, rest) = flags(a);
    let has = |c: char| f.contains(c);
    match name {
        "sh" => {
            let mut s = Shell::new();
            if a.first().is_some_and(|x| x == "-c") { return Ok(s.run(a.get(1).ok_or("-c needs a command")?)) }
            if let Some(file) = rest.first() { let mut r = 0; for l in ctx(fs::read_to_string(file), file)?.lines() { r = s.run(l) } return Ok(r) }
            if !io::stdin().is_terminal() { let mut r = 0; for l in io::stdin().lines() { r = s.run(&l.map_err(|e| e.to_string())?) } return Ok(r) }
            return Ok(s.interactive());
        }
        "echo" => { let n = a.first().is_some_and(|x| x == "-n"); print!("{}{}", a[n as usize..].join(" "), if n { "" } else { "\n" }) }
        "printf" => print!("{}", printf(a.first().ok_or("format missing")?, &a[1..])),
        "true" => {} "false" => return Ok(1),
        "pwd" => println!("{}", ctx(std::env::current_dir(), ".")?.display()),
        "clear" => print!("\x1b[H\x1b[2J\x1b[3J"),
        "sync" => unsafe { libc::sync() },
        "env" => for (k, v) in std::env::vars() { println!("{k}={v}") },
        "sleep" => std::thread::sleep(std::time::Duration::try_from_secs_f64(a.first().and_then(|s| s.parse().ok()).ok_or("seconds missing")?).map_err(|e| e.to_string())?),
        "ls" => { known(&f, "la1hAd")?; return ls(&rest, has('l'), has('a') || has('A'), has('1'), has('d')) }
        "cat" => { let mut o = io::stdout().lock(); for (n, mut i) in inputs(&rest)? { ctx(io::copy(&mut i, &mut o), n)?; } }
        "mkdir" => { known(&f, "p")?; for d in need(&rest)? { ctx(if has('p') { fs::create_dir_all(d) } else { fs::create_dir(d) }, d)? } }
        "rmdir" => for d in need(&rest)? { ctx(fs::remove_dir(d), d)? },
        "touch" => for p in need(&rest)? { let h = ctx(fs::OpenOptions::new().create(true).append(true).open(p), p)?; ctx(h.set_modified(std::time::SystemTime::now()), p)? },
        "ln" => { known(&f, "s")?; let [x, y] = rest[..] else { return Err("usage: ln [-s] target name".into()) }; ctx(if has('s') { std::os::unix::fs::symlink(x, y) } else { fs::hard_link(x, y) }, y)? }
        "rm" => {
            known(&f, "rfR")?;
            for p in need(&rest)? {
                if matches!(Path::new(p).components().next_back(), None | Some(std::path::Component::RootDir | std::path::Component::ParentDir | std::path::Component::CurDir)) { return Err(format!("refusing to remove '{p}'")) }
                let r = match fs::symlink_metadata(p) { Ok(m) if m.is_dir() => if has('r') || has('R') { fs::remove_dir_all(p) } else { return Err(format!("{p}: is a directory (use -r)")) }, Ok(_) => fs::remove_file(p), Err(e) => Err(e) };
                match r { Err(e) if has('f') && e.kind() == io::ErrorKind::NotFound => {} r => ctx(r, p)? }
            }
        }
        "cp" | "mv" => {
            known(&f, "rRaf")?;
            let (to, from) = need(&rest)?.split_last().ok_or("usage: source… target")?;
            if from.is_empty() { return Err("target missing".into()) }
            if from.len() > 1 && !Path::new(to).is_dir() { return Err(format!("{to}: not a directory")) }
            for s in from {
                let d = if Path::new(to).is_dir() { Path::new(to).join(Path::new(s).file_name().ok_or("bad source name")?) } else { PathBuf::from(to) };
                if let (Ok(x), Ok(y)) = (fs::metadata(s), fs::metadata(&d)) { if (x.dev(), x.ino()) == (y.dev(), y.ino()) { return Err(format!("{s}: source and target are the same")) } }
                if name == "mv" {
                    match fs::rename(s, &d) {
                        Err(e) if e.raw_os_error() == Some(libc::EXDEV) => { copy(Path::new(s), &d)?; ctx(if Path::new(s).is_dir() { fs::remove_dir_all(s) } else { fs::remove_file(s) }, s)? }
                        r => ctx(r, s)?,
                    }
                } else {
                    if Path::new(s).is_dir() && !(has('r') || has('R') || has('a')) { return Err(format!("{s}: is a directory (use -r)")) }
                    copy(Path::new(s), &d)?
                }
            }
        }
        "chmod" => { let (m, files) = rest.split_first().ok_or("mode missing")?; let m = u32::from_str_radix(m, 8).map_err(|_| "mode must be octal")?; for p in need(files)? { ctx(fs::set_permissions(p, fs::Permissions::from_mode(m)), p)? } }
        "grep" => {
            let (pat, files) = rest.split_first().ok_or("text missing")?;
            known(&f, "invrc")?;
            let low = |s: &str| if has('i') { s.to_lowercase() } else { s.to_string() };
            let (pat, mut hit) = (low(pat), false);
            let mut list: Vec<String> = files.iter().map(|s| s.to_string()).collect();
            if has('r') { list = vec![]; for p in if files.is_empty() { &["."][..] } else { files } { walk(Path::new(p), &mut |p, m| if m.is_file() { list.push(p.to_string_lossy().into_owned()) }) } }
            for (n, i) in inputs(&list.iter().map(String::as_str).collect::<Vec<_>>())? {
                let mut count = 0;
                for (k, l) in lines(i).enumerate() {
                    if low(&l).contains(&pat) == has('v') { continue }
                    hit = true; count += 1;
                    if !has('c') { println!("{}{}{l}", if list.len() > 1 { format!("{n}:") } else { String::new() }, if has('n') { format!("{}:", k + 1) } else { String::new() }) }
                }
                if has('c') { println!("{count}") }
            }
            return Ok(!hit as i32);
        }
        "head" | "tail" => {
            let (mut n, mut files, mut it) = (10usize, vec![], a.iter());
            while let Some(s) = it.next() {
                if s == "-n" { n = it.next().and_then(|v| v.parse().ok()).ok_or("bad count")? } else if let Some(v) = s.strip_prefix("-n").or(s.strip_prefix('-')).filter(|v| !v.is_empty()) { n = v.parse().map_err(|_| "bad count")? } else { files.push(s.as_str()) }
            }
            for (_, i) in inputs(&files)? {
                if name == "head" { for l in lines(i).take(n) { println!("{l}") } }
                else { let mut q = std::collections::VecDeque::new(); for l in lines(i) { q.push_back(l); if q.len() > n { q.pop_front(); } } for l in q { println!("{l}") } }
            }
        }
        "wc" => for (n, mut i) in inputs(&rest)? {
            let mut b = vec![]; ctx(i.read_to_end(&mut b), &n)?;
            let c = [b.iter().filter(|c| **c == b'\n').count(), b.split(|c| c.is_ascii_whitespace()).filter(|w| !w.is_empty()).count(), b.len()];
            let s: Vec<String> = c.iter().zip(['l', 'w', 'c']).filter(|(_, k)| f.is_empty() || has(*k)).map(|(v, _)| format!("{v:>7}")).collect();
            println!("{} {}", s.join(" "), if n == "-" { "" } else { &n });
        },
        "sort" | "uniq" => {
            known(&f, if name == "sort" { "rnu" } else { "c" })?;
            let mut v: Vec<String> = inputs(&rest)?.into_iter().flat_map(|(_, i)| lines(i)).collect();
            if name == "sort" {
                let num = |s: &str| s.split_whitespace().next().and_then(|w| w.parse::<f64>().ok()).unwrap_or(0.0);
                if has('n') { v.sort_by(|a, b| num(a).total_cmp(&num(b))) } else { v.sort() }
                if has('r') { v.reverse() }
                if has('u') { v.dedup() }
                for l in v { println!("{l}") }
            } else { for g in v.chunk_by(|a, b| a == b) { if has('c') { println!("{:>7} {}", g.len(), g[0]) } else { println!("{}", g[0]) } } }
        }
        "find" => {
            let root = a.first().filter(|s| !s.starts_with('-')).map_or(".", String::as_str);
            let pat = a.iter().position(|s| s == "-name").and_then(|i| a.get(i + 1));
            walk(Path::new(root), &mut |p, _| if pat.is_none_or(|g| crate::glob::matches(g.as_bytes(), p.file_name().unwrap_or_default().as_encoded_bytes())) { println!("{}", p.display()) });
        }
        "du" => for p in if rest.is_empty() { vec!["."] } else { rest } { let mut n = 0; walk(Path::new(p), &mut |_, m| n += m.blocks() * 512); println!("{:>10}  {p}", human(n)) },
        "df" => {
            println!("{:<24}{:>10}{:>10}{:>10}  Mounted on", "Filesystem", "Size", "Used", "Free");
            for l in ctx(fs::read_to_string("/proc/mounts"), "/proc/mounts")?.lines() {
                let w: Vec<&str> = l.split(' ').collect();
                let Ok(p) = std::ffi::CString::new(w[1]) else { continue };
                let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
                if unsafe { libc::statvfs(p.as_ptr(), &mut s) } != 0 || s.f_blocks == 0 { continue }
                let k = s.f_frsize as u64;
                println!("{:<24}{:>10}{:>10}{:>10}  {}", w[0], human(s.f_blocks as u64 * k), human((s.f_blocks as u64).saturating_sub(s.f_bfree as u64) * k), human(s.f_bavail as u64 * k), w[1]);
            }
        }
        "ps" => {
            println!("{:>6} {:>10}  Command", "PID", "Memory");
            let mut v: Vec<i32> = ctx(fs::read_dir("/proc"), "/proc")?.flatten().filter_map(|e| e.file_name().to_str()?.parse().ok()).collect();
            v.sort();
            for p in v {
                let c = fs::read_to_string(format!("/proc/{p}/cmdline")).unwrap_or_default().trim_end_matches('\0').replace('\0', " ");
                if c.is_empty() && !has('a') { continue } // kernel threads
                let st = fs::read_to_string(format!("/proc/{p}/status")).unwrap_or_default();
                let get = |k: &str| st.lines().find_map(|l| l.strip_prefix(k)).unwrap_or("").trim().to_string();
                println!("{p:>6} {:>10}  {}", human(get("VmRSS:").split(' ').next().and_then(|n| n.parse::<u64>().ok()).unwrap_or(0) * 1024), if c.is_empty() { format!("[{}]", get("Name:")) } else { c });
            }
        }
        "kill" => {
            let (sig, pids) = match a.first().and_then(|s| s.strip_prefix('-')) { Some(s) => (s.parse::<i32>().map_err(|_| "signal must be a number")?, &a[1..]), None => (libc::SIGTERM, a) };
            if pids.is_empty() { return Err("PID missing".into()) }
            for p in pids { let n: i32 = p.parse().map_err(|_| format!("{p}: not a PID"))?; if unsafe { libc::kill(n, sig) } != 0 { return Err(format!("{p}: {}", io::Error::last_os_error())) } }
        }
        "free" => for l in ctx(fs::read_to_string("/proc/meminfo"), "/proc/meminfo")?.lines().take(5) { println!("{l}") },
        "uname" => {
            let mut u: libc::utsname = unsafe { std::mem::zeroed() };
            unsafe { libc::uname(&mut u) };
            let s = |c: &[libc::c_char]| unsafe { std::ffi::CStr::from_ptr(c.as_ptr()) }.to_string_lossy().into_owned();
            println!("{}", if has('a') { format!("{} {} {} {}", s(&u.sysname), s(&u.nodename), s(&u.release), s(&u.machine)) } else if has('r') { s(&u.release) } else if has('m') { s(&u.machine) } else { s(&u.sysname) })
        }
        "date" => { let off = desktop::app::Settings::load().utc_offset; let t = now_secs() + off as i64 * 3600; let (y, m, d, h, mi, _) = civil(t); println!("{y}-{m:02}-{d:02} {h:02}:{mi:02}:{:02} UTC{off:+}", t.rem_euclid(60)) }
        "uptime" => { let s = ctx(fs::read_to_string("/proc/uptime"), "/proc/uptime")?; let n = s.split('.').next().and_then(|n| n.parse::<u64>().ok()).unwrap_or(0); println!("up {}d {}h {}m {}s", n / 86400, n / 3600 % 24, n / 60 % 60, n % 60) }
        "hexdump" => for (n, mut i) in inputs(&rest)? {
            let (mut b, mut off) = (vec![], 0);
            loop {
                b.clear();
                if ctx(i.by_ref().take(16).read_to_end(&mut b), &n)? == 0 { break }
                println!("{off:08x}  {:<48} |{}|", b.iter().map(|x| format!("{x:02x} ")).collect::<String>(), b.iter().map(|c| if (32..127).contains(c) { *c as char } else { '.' }).collect::<String>());
                off += b.len();
            }
        },
        "dmesg" => {
            let mut b = vec![0u8; 1 << 20];
            let n = unsafe { klog(b.as_mut_ptr(), b.len() as i32) };
            if n < 0 { return Err(io::Error::last_os_error().to_string()) }
            for l in String::from_utf8_lossy(&b[..n as usize]).lines() { println!("{}", l.split_once('>').filter(|(p, _)| p.starts_with('<')).map_or(l, |p| p.1)) }
        }
        "lsmod" => for l in ctx(fs::read_to_string("/proc/modules"), "/proc/modules")?.lines() { let w: Vec<&str> = l.split(' ').collect(); println!("{:<28}{:>10}  {}", w[0], w[1], w[3].trim_end_matches(',')) },
        "ip" => ip()?,
        "ping" => return ping(rest.first().ok_or("host missing")?),
        "wget" => return wget(rest.first().ok_or("address missing")?, a.iter().position(|s| s == "-O").and_then(|i| a.get(i + 1)).map(String::as_str)),
        "reboot" | "poweroff" => unsafe { libc::sync(); if libc::kill(1, if name == "reboot" { libc::SIGTERM } else { libc::SIGUSR2 }) != 0 { return Err(io::Error::last_os_error().to_string()) } },
        "help" => println!("Tools: {}\nIn the shell: cd exit export unset history, | > >> < 2> 2>&1 && || ; &, $VAR, * ? [a-z]", NAMES.join(" ")),
        _ => return Err("no such tool; try help".into()),
    }
    Ok(0)
}

#[cfg(target_os = "linux")] unsafe fn klog(b: *mut u8, n: i32) -> i32 { libc::klogctl(3, b.cast(), n) }
#[cfg(not(target_os = "linux"))] unsafe fn klog(_: *mut u8, _: i32) -> i32 { -1 }

fn need<'a, 'b>(v: &'b [&'a str]) -> Result<&'b [&'a str], String> { if v.is_empty() { Err("file name missing".into()) } else { Ok(v) } }
fn lines(r: impl Read) -> impl Iterator<Item = String> {
    let mut r = BufReader::new(r);
    std::iter::from_fn(move || { let mut b = vec![]; match r.read_until(b'\n', &mut b) { Ok(n) if n > 0 => { if b.last() == Some(&b'\n') { b.pop(); } Some(String::from_utf8_lossy(&b).into_owned()) } _ => None } })
}
fn walk(p: &Path, f: &mut dyn FnMut(&Path, &fs::Metadata)) {
    let Ok(m) = fs::symlink_metadata(p) else { return };
    f(p, &m);
    if m.is_dir() { let mut v: Vec<_> = fs::read_dir(p).into_iter().flatten().flatten().map(|e| e.path()).collect(); v.sort(); for c in v { walk(&c, f) } }
}
fn copy(from: &Path, to: &Path) -> Result<(), String> {
    let m = ctx(fs::symlink_metadata(from), from)?;
    if m.is_symlink() { return ctx(fs::read_link(from).and_then(|t| std::os::unix::fs::symlink(t, to)), to) }
    if !m.is_dir() { return ctx(fs::copy(from, to), from).map(|_| ()) }
    let kids: Vec<PathBuf> = ctx(fs::read_dir(from), from)?.flatten().map(|e| e.path()).collect();
    if !to.is_dir() { ctx(fs::create_dir(to), to)? }
    let inside = ctx(to.canonicalize(), to)?;
    for k in kids { if k.canonicalize().is_ok_and(|k| inside.starts_with(k)) { return Err("cannot copy a directory into itself".into()) } copy(&k, &to.join(k.file_name().unwrap_or_default()))? }
    Ok(())
}

fn printf(fmt: &str, args: &[String]) -> String {
    let (mut o, mut c, mut a) = (String::new(), fmt.chars(), args.iter());
    while let Some(ch) = c.next() {
        match ch {
            '\\' => match c.next() { Some('n') => o.push('\n'), Some('t') => o.push('\t'), Some('r') => o.push('\r'), Some('e') => o.push('\x1b'), Some(x) => o.push(x), None => o.push('\\') },
            '%' => match c.next() { Some('s' | 'd') => o.push_str(a.next().map_or("", |s| s)), Some('%') => o.push('%'), Some(x) => { o.push('%'); o.push(x) } None => o.push('%') },
            x => o.push(x),
        }
    }
    o
}

fn ls(paths: &[&str], long: bool, all: bool, one: bool, dir: bool) -> R {
    let tty = io::stdout().is_terminal();
    let paint = |n: &str, m: &fs::Metadata| if !tty { n.to_string() } else if m.is_dir() { format!("\x1b[1;34m{n}\x1b[0m") } else if m.is_symlink() { format!("\x1b[36m{n}\x1b[0m") } else if m.mode() & 0o111 != 0 { format!("\x1b[32m{n}\x1b[0m") } else { n.to_string() };
    let zone = if long { desktop::app::Settings::load().utc_offset as i64 * 3600 } else { 0 };
    let show = |mut v: Vec<(String, PathBuf)>| -> Result<(), String> {
        v.sort();
        let v: Vec<_> = v.into_iter().filter_map(|(n, p)| Some((n, fs::symlink_metadata(&p).ok()?, p))).collect();
        if long {
            for (n, m, p) in &v {
                let bits: String = (0..9).map(|i| if m.mode() >> (8 - i) & 1 == 1 { b"rwxrwxrwx"[i] as char } else { '-' }).collect();
                let (y, mo, d, h, mi, _) = civil(m.mtime() + zone);
                let link = if m.is_symlink() { format!(" -> {}", fs::read_link(p).unwrap_or_default().display()) } else { String::new() };
                println!("{}{bits} {:>10} {y}-{mo:02}-{d:02} {h:02}:{mi:02} {}{link}", if m.is_dir() { 'd' } else if m.is_symlink() { 'l' } else { '-' }, m.len(), paint(n, m));
            }
        } else if one || !tty { for (n, m, _) in &v { println!("{}", paint(n, m)) } }
        else if !v.is_empty() {
            let mut ws: libc::winsize = unsafe { std::mem::zeroed() };
            unsafe { libc::ioctl(1, libc::TIOCGWINSZ, &mut ws) };
            let w = v.iter().map(|e| e.0.chars().count()).max().unwrap_or(0) + 2;
            let cols = (if ws.ws_col > 0 { ws.ws_col as usize } else { 80 } / w).max(1);
            for row in v.chunks(cols) { println!("{}", row.iter().map(|(n, m, _)| format!("{}{}", paint(n, m), " ".repeat(w - n.chars().count()))).collect::<String>().trim_end()) }
        }
        Ok(())
    };
    let paths = if paths.is_empty() { &["."][..] } else { paths };
    let (mut files, mut dirs) = (vec![], vec![]);
    for p in paths { ctx(fs::symlink_metadata(p), p)?; if Path::new(p).is_dir() && !dir { dirs.push(*p) } else { files.push((p.to_string(), PathBuf::from(p))) } }
    show(files)?;
    for d in &dirs {
        if paths.len() > 1 { println!("{d}:") }
        show(ctx(fs::read_dir(d), d)?.flatten().map(|e| (e.file_name().to_string_lossy().into_owned(), e.path())).filter(|e| all || !e.0.starts_with('.')).collect())?;
    }
    Ok(0)
}

fn ip() -> Result<(), String> {
    let mut p: *mut libc::ifaddrs = std::ptr::null_mut();
    unsafe {
        if libc::getifaddrs(&mut p) != 0 { return Err(io::Error::last_os_error().to_string()) }
        let mut q = p;
        while !q.is_null() {
            let a = &*q;
            if !a.ifa_addr.is_null() && (*a.ifa_addr).sa_family as i32 == libc::AF_INET {
                let v = |s: *mut libc::sockaddr| if s.is_null() { 0 } else { u32::from_be((*(s as *const libc::sockaddr_in)).sin_addr.s_addr) };
                println!("{:<10} {}/{}", std::ffi::CStr::from_ptr(a.ifa_name).to_string_lossy(), std::net::Ipv4Addr::from(v(a.ifa_addr)), v(a.ifa_netmask).count_ones());
            }
            q = a.ifa_next;
        }
        libc::freeifaddrs(p);
    }
    Ok(())
}

fn ping(host: &str) -> R {
    use std::net::{SocketAddr, ToSocketAddrs, UdpSocket};
    use std::os::fd::FromRawFd;
    let to = ctx((host, 0).to_socket_addrs(), host)?.find(SocketAddr::is_ipv4).ok_or("no IPv4 address")?;
    // Not a raw socket, which only root may have: the kernel fills in the identifier and passes on only our answers.
    let fd = unsafe { libc::socket(libc::AF_INET, libc::SOCK_DGRAM, libc::IPPROTO_ICMP) };
    if fd < 0 { return Err(io::Error::last_os_error().to_string()) }
    let s = unsafe { UdpSocket::from_raw_fd(fd) };
    let mut got = 0;
    for seq in 0..4u8 {
        let mut m = [8, 0, 0, 0, 0, 0, 0, seq, 1, 2, 3, 4, 5, 6, 7, 8];
        let mut sum: u32 = m.chunks(2).map(|c| u16::from_be_bytes([c[0], c[1]]) as u32).sum();
        while sum >> 16 != 0 { sum = (sum & 0xffff) + (sum >> 16) }
        m[2..4].copy_from_slice(&(!(sum as u16)).to_be_bytes());
        let t = std::time::Instant::now();
        s.send_to(&m, to).map_err(|e| e.to_string())?;
        let mut ok = false;
        while let Some(left) = std::time::Duration::from_secs(1).checked_sub(t.elapsed()).filter(|d| !d.is_zero()) {
            let _ = s.set_read_timeout(Some(left));
            let mut b = [0u8; 256];
            let Ok(n) = s.recv(&mut b) else { break };
            if n >= 8 && b[0] == 0 && b[6..8] == [0, seq] { ok = true; break }
        }
        if ok { got += 1; println!("{} answered in {:.1} ms", to.ip(), t.elapsed().as_secs_f64() * 1000.0); std::thread::sleep(std::time::Duration::from_millis(300)) } else { println!("{}: no answer", to.ip()) }
    }
    Ok((got == 0) as i32)
}

fn wget(url: &str, out: Option<&str>) -> R {
    let mut r = crate::http::get(url)?;
    let path = r.url.strip_prefix("http://").unwrap_or(&r.url).split_once('/').map_or("", |p| p.1);
    let name = out.map(String::from).unwrap_or_else(|| path.split('?').next().and_then(|p| p.rsplit('/').next()).filter(|n| !n.is_empty() && *n != "..").unwrap_or("index.html").to_string());
    let n = if name == "-" { io::copy(&mut r.body, &mut io::stdout()) } else {
        if out.is_none() && Path::new(&name).exists() { return Err(format!("{name} already exists; choose a name with -O")) }
        io::copy(&mut r.body, &mut ctx(File::create(&name), &name)?)
    }.map_err(|e| e.to_string())?;
    if r.len.is_some_and(|l| l != n) { return Err("the download was cut short".into()) }
    if name != "-" { println!("{name}: {}", human(n)) }
    Ok(0)
}
