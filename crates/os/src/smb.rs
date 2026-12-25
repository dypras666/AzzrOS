// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! Shared folders of other computers: listing them, and mounting them under /net/USER.
//! Everybody may do that for themselves, so this runs as root for its caller, who is not to be trusted.
use crate::{disk, modules::Modules, session};
use std::fs;
use std::io::{self, IsTerminal};
use std::net::TcpStream;
use std::time::Duration;

pub const ROOT: &str = "/net";
/// Exit codes the desktop tells apart; anything else is an error with a message.
pub const WRONG_PASSWORD: i32 = 10;
pub const UNREACHABLE: i32 = 11;
pub const NO_SUCH_SHARE: i32 = 12;

const USAGE: &str = "usage: smb list HOST [-u USER] | smb mount //HOST/SHARE [-u USER] | smb umount FOLDER   (the password is read from standard input)";

/// Loads what the kernel needs for either side of file sharing. It would normally ask modprobe for the ciphers.
pub fn load_drivers(main: &str) -> bool {
    let m = Modules::load();
    for name in ["cmac", "ghash_generic", "gcm", "ccm", "nls_utf8"] { m.insert(name); }
    m.insert(main)
}

fn password() -> io::Result<String> {
    let mut s = String::new();
    let mut old: libc::termios = unsafe { std::mem::zeroed() };
    let hide = io::stdin().is_terminal() && unsafe { libc::tcgetattr(0, &mut old) } == 0;
    if hide {
        eprint!("Password: ");
        let mut t = old;
        t.c_lflag &= !libc::ECHO;
        unsafe { libc::tcsetattr(0, libc::TCSANOW, &t) };
    }
    let r = io::stdin().read_line(&mut s);
    if hide { eprintln!(); unsafe { libc::tcsetattr(0, libc::TCSANOW, &old) }; }
    r?;
    Ok(s.trim_end_matches(['\r', '\n']).to_string())
}

pub fn run(a: &[String]) -> Result<i32, String> {
    let user_at = a.iter().position(|x| x == "-u");
    let user = match user_at { Some(i) => a.get(i + 1).ok_or(USAGE)?.as_str(), None => "" };
    let mut words = a.iter().enumerate().filter(|(i, _)| user_at.is_none_or(|u| *i != u && *i != u + 1)).map(|(_, w)| w.as_str());
    let (Some(action), Some(what), None) = (words.next(), words.next(), words.next()) else { return Err(USAGE.into()) };
    let secret = || if user.is_empty() { Ok(String::new()) } else { password().map_err(|e| e.to_string()) };
    let me = accounts::Store::system().by_uid(session::caller()).ok_or("no such user")?;
    let mine = format!("{ROOT}/{}", me.name);
    // Needs none of root's rights, and listens to a stranger.
    if action == "list" { session::become_user(&me).map_err(|e| e.to_string())? }
    match action {
        "list" => match net::smb::shares(what.trim_start_matches('/'), user, &secret()?) {
            Ok(list) => { for s in list { println!("{}\t{}", s.name, s.note) } Ok(0) }
            Err(e) => {
                eprintln!("smb: {what}: {e}");
                Ok(match e { net::smb::Error::Login | net::smb::Error::Denied => WRONG_PASSWORD, net::smb::Error::Unreachable(_) => UNREACHABLE, net::smb::Error::Other(_) => 1 })
            }
        },
        "mount" => mount(what, user, &secret()?, &me, &mine),
        "umount" => {
            let at = what.strip_prefix("//").map_or(what.to_string(), |w| format!("{mine}/{w}"));
            let c = std::ffi::CString::new(at.as_str()).map_err(|e| e.to_string())?;
            if !at.starts_with(&format!("{mine}/")) || !is_mounted(&at) { return Err(format!("{at}: not a network folder")) }
            if unsafe { libc::umount2(c.as_ptr(), 0) } != 0 { return Err(format!("{at}: {}", io::Error::last_os_error())) }
            tidy(&at);
            Ok(0)
        }
        _ => Err(USAGE.into()),
    }
}

/// Removes the folder something was mounted on, and those around it once they are empty.
fn tidy(at: &str) { for p in std::path::Path::new(at).ancestors().take(3) { let _ = fs::remove_dir(p); } }

/// A user has logged out: take their network folders away.
pub fn release(user: &str) {
    for at in mounted().into_iter().filter(|m| m.starts_with(&format!("{ROOT}/{user}/"))) {
        if let Ok(c) = std::ffi::CString::new(at.as_str()) { unsafe { libc::umount2(c.as_ptr(), libc::MNT_DETACH) }; }
        tidy(&at);
    }
}

fn mount(what: &str, user: &str, password: &str, me: &accounts::User, mine: &str) -> Result<i32, String> {
    let (host, share) = what.trim_start_matches('/').split_once('/').filter(|(h, s)| !h.is_empty() && !s.is_empty()).ok_or(USAGE)?;
    let share = share.trim_end_matches('/');
    // These would end up as further mount options, or outside of /net.
    let odd = |s: &str| s.contains([',', '\\', '\0', '\n']) || s.split('/').any(|p| p == ".." || p == ".");
    let (domain, name) = net::split_user(user);
    if odd(host) || odd(share) || odd(domain) || odd(name) || share.contains('/') { return Err(format!("{what}: this name cannot be used")) }
    let (bare, port) = net::resolve::split_port(host, 445);
    let address = match net::resolve::lookup(bare, port).and_then(|a| TcpStream::connect_timeout(&a, Duration::from_secs(6)).map(|_| a)) {
        Ok(a) => a,
        Err(e) => { eprintln!("smb: {host}: {e}"); return Ok(UNREACHABLE) }
    };
    let at = format!("{mine}/{host}/{share}");
    if is_mounted(&at) { println!("{at}"); return Ok(0) }
    load_drivers("cifs");
    fs::create_dir_all(&at).map_err(|e| format!("{at}: {e}"))?;
    let mut o = format!("ip={},port={port},unc=\\\\{bare}\\{share},iocharset=utf8,soft,echo_interval=10,uid={},gid={},forceuid,forcegid,file_mode=0700,dir_mode=0700", address.ip(), me.uid, me.gid);
    if !domain.is_empty() { o += &format!(",domain={domain}") }
    // A comma inside the password is written twice.
    o += &format!(",username={},password={}", if name.is_empty() { "guest" } else { name }, password.replace(',', ",,"));
    match disk::mount(&format!("//{bare}/{share}"), &at, "cifs", libc::MS_NOSUID | libc::MS_NODEV, &o) {
        Ok(()) => { println!("{at}"); Ok(0) }
        Err(e) => {
            tidy(&at);
            eprintln!("smb: {what}: {e}");
            Ok(match e.raw_os_error() {
                Some(libc::EACCES | libc::EPERM | libc::EKEYREJECTED | libc::EKEYEXPIRED) => WRONG_PASSWORD,
                Some(libc::ENOENT | libc::ENXIO) => NO_SUCH_SHARE,
                Some(libc::EHOSTDOWN | libc::EHOSTUNREACH | libc::ETIMEDOUT | libc::ECONNREFUSED) => UNREACHABLE,
                _ => 1,
            })
        }
    }
}

/// Folders of other computers that are mounted now.
pub fn mounted() -> Vec<String> {
    let unescape = |s: &str| s.replace("\\040", " ").replace("\\011", "\t").replace("\\134", "\\");
    fs::read_to_string("/proc/mounts").unwrap_or_default().lines().filter_map(|l| { let mut w = l.split(' ').skip(1); let at = w.next()?; (w.next()? == "cifs").then(|| unescape(at)) }).collect()
}
fn is_mounted(at: &str) -> bool { mounted().iter().any(|m| m == at) }
