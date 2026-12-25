// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! Who is at the computer: logging in, acting as somebody else, and managing accounts.
use crate::{homes, record};
use accounts::{Error, Store, User};
use desktop::app::Settings;
use desktop::gate::{New, System};
use std::fs::{self, File, OpenOptions};
use std::io::{self, IsTerminal, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::Duration;

type R = Result<i32, String>;

/// Tools that keep root's rights when somebody else starts them. Each decides for itself what its caller may do.
const TRUSTED: [&str; 12] = ["sudo", "su", "passwd", "chkpwd", "poweroff", "reboot", "update", "kernel", "smb", "dpkg", "store", "log"];
/// Those of them that have nothing to decide: anybody but an administrator uses them with their own rights only.
const ADMIN: [&str; 3] = ["dpkg", "store", "log"];
static CALLER: AtomicU32 = AtomicU32::new(0);
pub fn caller() -> u32 { CALLER.load(Ordering::Relaxed) }
/// Whether whoever started this tool may change the system.
pub fn may_administer() -> bool { let s = Store::system(); caller() == 0 || s.by_uid(caller()).is_some_and(|u| s.is_admin(&u.name)) }

/// The groups of a user, as numbers.
fn groups_of(u: &User) -> Vec<libc::gid_t> { Store::system().groups(u).iter().map(|g| g.0).chain([homes::USERS]).collect() }
/// Who started this tool: the user, the group and all groups. Somebody without an account has none that count.
fn caller_ids() -> (libc::uid_t, libc::gid_t, Vec<libc::gid_t>) {
    if caller() == 0 { return (0, 0, vec![0]) }
    Store::system().by_uid(caller()).map_or((caller(), 65534, vec![]), |u| (u.uid, u.gid, groups_of(&u)))
}

/// Open a file with the rights of whoever started this tool, not with root's.
pub fn open_for_caller(p: &std::path::Path) -> io::Result<File> {
    let (uid, gid, groups) = caller_ids();
    unsafe {
        if libc::setgroups(groups.len(), groups.as_ptr()) != 0 { return Err(io::Error::last_os_error()) }
        libc::setfsgid(gid);
        libc::setfsuid(uid);
        // These two do not say whether they worked, except by what they return the next time.
        let done = libc::setfsuid(uid) as libc::uid_t == uid && libc::setfsgid(gid) as libc::gid_t == gid;
        let f = if done { File::open(p) } else { Err(io::ErrorKind::PermissionDenied.into()) };
        libc::setfsuid(0);
        libc::setfsgid(0);
        libc::setgroups(1, [0].as_ptr());
        f
    }
}

/// For a tool that may have kept root's rights and finds that it does not need them.
pub fn give_up_root() {
    if unsafe { libc::geteuid() } != 0 { return }
    let (uid, gid, groups) = caller_ids();
    if uid != 0 && unsafe { libc::setgroups(groups.len(), groups.as_ptr()) != 0 || libc::setresgid(gid, gid, gid) != 0 || libc::setresuid(uid, uid, uid) != 0 || libc::setuid(0) == 0 } { std::process::abort() }
}

/// The file is setuid root for the sake of the tools above; all others give that up here, before they do anything.
pub fn confine(name: &str) {
    let (real, effective) = unsafe { (libc::getuid(), libc::geteuid()) };
    CALLER.store(real, Ordering::Relaxed);
    if real == effective { return }
    let trusted = TRUSTED.contains(&name) && (!ADMIN.contains(&name) || may_administer());
    let ok = unsafe {
        if trusted {
            let keep: Vec<_> = ["TERM", "AMR_VOLATILE"].iter().filter_map(|k| Some((*k, std::env::var_os(k)?))).collect();
            for (k, _) in std::env::vars_os() { std::env::remove_var(k) }
            for (k, v) in keep { std::env::set_var(k, v) }
            std::env::set_var("PATH", "/bin:/usr/bin");
            std::env::set_var("HOME", "/root");
            libc::umask(0o022);
            libc::setgroups(1, [0].as_ptr()) == 0 && libc::setresgid(0, 0, 0) == 0 && libc::setresuid(0, 0, 0) == 0
        } else { libc::setresuid(real, real, real) == 0 && libc::geteuid() == real }
    };
    if !ok { std::process::abort() }
}

/// Become `u` for good.
pub fn become_user(u: &User) -> io::Result<()> {
    let groups = groups_of(u);
    unsafe {
        if libc::setgroups(groups.len(), groups.as_ptr()) != 0 || libc::setgid(u.gid) != 0 || libc::setuid(u.uid) != 0 { return Err(io::Error::last_os_error()) }
        if u.uid != 0 && libc::setuid(0) == 0 { std::process::abort() }
    }
    for (k, v) in [("HOME", u.home.as_os_str()), ("USER", u.name.as_ref()), ("LOGNAME", u.name.as_ref()), ("SHELL", u.shell.as_ref())] { std::env::set_var(k, v) }
    std::env::set_current_dir(&u.home).or_else(|_| std::env::set_current_dir("/"))
}

fn run_shell(u: &User, args: &[String]) -> R { Err(format!("{}: {}", u.shell, Command::new(&u.shell).arg0("-sh").args(args).exec())) }
/// Guessing should take a while.
fn slow<T>(r: Result<T, Error>) -> Result<T, Error> { if r.is_err() { std::thread::sleep(Duration::from_millis(1500)) } r }
fn say(e: impl std::fmt::Display) -> String { e.to_string() }

/// Whether this is the password of `name`. If not, that is written down as something `who` did, before the wait, which can be cut short.
fn check(s: &Store, name: &str, password: &str, who: &str, tried: &str) -> Result<(), Error> {
    let r = s.verify(name, password);
    if r.is_err() { record::login(who, &format!("wrong password{tried}")) }
    slow(r)
}
/// What was typed in as a name, if it is one. Anything else stays out of the log: it may be a password that went into the wrong field.
fn known<'a>(s: &Store, name: &'a str) -> &'a str { if s.user(name).is_some() { name } else { "(unknown)" } }

// ---- asking on a terminal --------------------------------------------------------------

/// One line, read byte by byte so that whatever follows is left for the next program.
fn line(f: &mut impl Read) -> Result<String, String> {
    let (mut v, mut b) = (vec![], [0]);
    while v.len() < 4096 { match f.read(&mut b) { Ok(1) if b[0] == b'\n' => break, Ok(1) => v.push(b[0]), Ok(_) if v.is_empty() => return Err("no input".into()), Ok(_) => break, Err(e) if e.kind() == io::ErrorKind::Interrupted => {} Err(e) => return Err(say(e)) } }
    String::from_utf8(v).map_err(|_| "that is not text".into())
}

/// A password: typed unseen on the terminal, or a plain line when a program provides it.
fn secret(prompt: &str, stdin: bool) -> Result<String, String> {
    if stdin { return line(&mut io::stdin()) }
    let mut t = OpenOptions::new().read(true).write(true).open("/dev/tty").map_err(|_| "a terminal is needed to ask for the password")?;
    let _ = write!(t, "{prompt}");
    let (mut v, mut b) = (vec![], [0]);
    unsafe {
        let mut m: libc::termios = std::mem::zeroed();
        libc::tcgetattr(t.as_raw_fd(), &mut m);
        let old = m;
        // Without signals too: being stopped here would leave the terminal mute.
        m.c_lflag &= !(libc::ECHO | libc::ICANON | libc::ISIG);
        m.c_iflag |= libc::ICRNL;
        libc::tcsetattr(t.as_raw_fd(), libc::TCSAFLUSH, &m);
        let r = loop {
            match t.read(&mut b) { Ok(1) => {} Err(e) if e.kind() == io::ErrorKind::Interrupted => continue, _ => break Err("no input") }
            match b[0] { b'\n' => break Ok(()), 3 | 4 => break Err("cancelled"), 8 | 127 => { while v.pop().is_some_and(|c: u8| c & 0xc0 == 0x80) {} } 21 => v.clear(), c => v.push(c) }
        };
        libc::tcsetattr(t.as_raw_fd(), libc::TCSAFLUSH, &old);
        let _ = writeln!(t);
        r?;
    }
    String::from_utf8(v).map_err(|_| "that is not text".into())
}

fn ask(prompt: &str, default: &str) -> Result<String, String> {
    show(prompt, default);
    reply(default)
}
fn show(prompt: &str, default: &str) {
    if default.is_empty() { print!("{prompt}: ") } else { print!("{prompt} [{default}]: ") }
    let _ = io::stdout().flush();
}
fn reply(default: &str) -> Result<String, String> {
    let l = line(&mut io::stdin())?.trim().to_string();
    Ok(if l.is_empty() { default.into() } else { l })
}

fn new_password(stdin: bool) -> Result<String, String> {
    let p = secret("New password: ", stdin)?;
    accounts::check_password(&p).map_err(say)?;
    if !stdin && secret("Repeat it: ", false)? != p { return Err("the passwords are not the same".into()) }
    Ok(p)
}

// ---- tools -----------------------------------------------------------------------------

/// The text login of a serial console. On a new computer it does what the wizard does on a screen.
fn login() -> R {
    let s = Store::system();
    let tty = fs::read_link("/proc/self/fd/0").unwrap_or_default().display().to_string();
    unsafe {
        let mut m: libc::termios = std::mem::zeroed();
        if libc::tcgetattr(0, &mut m) == 0 {
            m.c_lflag |= libc::ICANON | libc::ECHO | libc::ECHOE | libc::ISIG;
            m.c_iflag |= libc::ICRNL;
            m.c_oflag |= libc::OPOST | libc::ONLCR;
            libc::tcsetattr(0, libc::TCSANOW, &m);
        }
    }
    loop {
        println!("\nSigerOS on {}\n", s.host());
        if s.users().is_empty() {
            println!("Nobody has an account here yet. This one will be the administrator.");
            if let Err(e) = first_account() { println!("\n{e}"); std::thread::sleep(Duration::from_secs(1)) }
            continue;
        }
        // An account that is being made on the screen is of use only once its files are in place.
        drop(making().map_err(say)?);
        let name = ask("login", "")?;
        if name.is_empty() { continue }
        let r = secret("Password: ", false).and_then(|p| check(&s, &name, &p, known(&s, &name), &format!(" on {tty}")).map_err(say)).and_then(|_| s.user(&name).ok_or("no such user".into()));
        match r {
            Ok(u) => { if let Err(e) = homes::attach(&u) { println!("{}: {e}", u.home.display()) } record::login(&u.name, &format!("logged in on {tty}")); become_user(&u).map_err(say)?; return run_shell(&u, &[]) }
            Err(e) => println!("{e}"),
        }
    }
}

fn first_account() -> Result<(), String> {
    let host = Store::system().host();
    show("Computer name", &host);
    // The same may be going on on the screen. Whoever finishes there need not answer here as well.
    loop {
        let mut p = libc::pollfd { fd: 0, events: libc::POLLIN, revents: 0 };
        if unsafe { libc::poll(&mut p, 1, 1000) } != 0 { break }
        if !Store::system().users().is_empty() { println!(); return Ok(()) }
    }
    let host = reply(&host)?;
    accounts::check_host(&host).map_err(say)?;
    let offset = ask("Hours ahead of UTC", "7")?.trim_start_matches('+').parse().ok().filter(|n| (-12..=14).contains(n)).ok_or("that is not a time zone")?;
    let full = ask("Your full name", "")?;
    let user = ask("User name", &accounts::suggest(&full))?;
    accounts::check_name(&user).map_err(say)?;
    let password = new_password(false)?;
    create(&New { full, user, password, host, autologin: false, settings: Settings { utc_offset: offset, ..Settings::default() } }).map_err(say)
}

fn sudo(a: &[String]) -> R {
    let s = Store::system();
    let (mut stdin, mut to, mut shell, mut i) = (false, "root", false, 0);
    while let Some(f) = a.get(i).filter(|f| f.starts_with('-')) {
        i += 1;
        match f.as_str() { "-S" => stdin = true, "-u" => { to = a.get(i).ok_or("user missing after -u")?; i += 1 } "-i" | "-s" => shell = true, "--" => break, f => return Err(format!("unknown option {f}")) }
    }
    let cmd = if shell { vec!["sh".to_string()] } else { a[i..].to_vec() };
    if cmd.is_empty() { return Err("usage: sudo [-S] [-u user] command…, or sudo -s for a shell".into()) }
    let to = s.user(to).ok_or("no such user")?;
    if caller() != 0 {
        let me = s.by_uid(caller()).ok_or("no such user")?;
        // Refusals do not say what was to be run: anybody could fill the log with that.
        if !s.is_admin(&me.name) { record::login(&me.name, "not an administrator, refused: sudo"); return Err(say(Error::NotAllowed)) }
        let mut left = if stdin { 1 } else { 3 };
        loop {
            left -= 1;
            match check(&s, &me.name, &secret(&format!("Password of {}: ", me.name), stdin)?, &me.name, " for sudo") { Ok(()) => break, Err(e) if left == 0 => return Err(say(e)), Err(e) => eprintln!("sudo: {e}") }
        }
        // What is run, but not with what: that may contain a password.
        record::login(&me.name, &format!("sudo {} as {}", cmd[0], to.name));
        std::env::set_var("SUDO_USER", &me.name);
    }
    let here = std::env::current_dir();
    become_user(&to).map_err(say)?;
    if let Ok(d) = here { let _ = std::env::set_current_dir(d); }
    Err(format!("{}: {}", cmd[0], Command::new(&cmd[0]).args(&cmd[1..]).exec()))
}

fn su(a: &[String]) -> R {
    let s = Store::system();
    let mut a: Vec<String> = a.iter().filter(|x| *x != "-").cloned().collect();
    let name = if a.first().is_some_and(|x| !x.starts_with('-')) { a.remove(0) } else { "root".into() };
    let u = s.user(&name).filter(|u| u.uid == 0 || u.uid >= accounts::FIRST_UID).ok_or("no such user")?;
    if u.uid == 0 && caller() != 0 { return Err("root has no password; use sudo -s".into()) }
    if caller() != 0 {
        let who = record::who();
        check(&s, &name, &secret(&format!("Password of {name}: "), false)?, &who, &format!(" for su to {name}")).map_err(say)?;
        record::login(&who, &format!("su to {name}"));
    }
    if u.uid != 0 { homes::attach(&u).map_err(say)? }
    become_user(&u).map_err(say)?;
    run_shell(&u, &a)
}

fn passwd(a: &[String]) -> R {
    let s = Store::system();
    let stdin = !io::stdin().is_terminal();
    let me = s.by_uid(caller()).ok_or("no such user")?.name;
    let name = a.first().unwrap_or(&me);
    if caller() != 0 {
        if *name != me { return Err(say(Error::NotAllowed)) }
        check(&s, name, &secret("Current password: ", stdin)?, name, " for changing it").map_err(say)?;
    }
    s.set_password(name, &new_password(stdin)?).map_err(say)?;
    record::change(&format!("changed the password of {name}"));
    if !stdin { println!("The password of {name} has been changed.") }
    Ok(0)
}

/// Lets the lock screen, which runs as the user, check that user's password. Nobody else's.
fn chkpwd() -> R {
    let s = Store::system();
    let me = s.by_uid(caller()).ok_or("no such user")?;
    check(&s, &me.name, &line(&mut io::stdin())?, &me.name, " on the lock screen").map_err(say)?;
    record::login(&me.name, "unlocked the screen");
    Ok(0)
}

fn needs_root() -> Result<(), String> { if unsafe { libc::geteuid() } == 0 { Ok(()) } else { Err(say(Error::NotAllowed)) } }

fn manage(tool: &str, a: &[String]) -> R {
    needs_root()?;
    let s = Store::system();
    let (mut full, mut admin, mut auto, mut stdin, mut wipe, mut away, mut name) = (None, None, None, false, false, false, None);
    let mut it = a.iter();
    while let Some(f) = it.next() {
        let mut value = || it.next().cloned().ok_or(format!("value missing after {f}"));
        match (tool, f.as_str()) {
            ("useradd" | "usermod", "-c") => full = Some(value()?),
            ("useradd", "-G") | ("usermod", "-aG" | "-rG") => { if f == "-rG" { away = true } if value()? != accounts::ADMINS { return Err(format!("the only group to join is {}", accounts::ADMINS)) } admin = Some(!away) }
            ("usermod", "--autologin") => auto = Some(match value()?.as_str() { "yes" => true, "no" => false, _ => return Err("yes or no?".into()) }),
            ("useradd", "-P") => stdin = true,
            ("useradd", "-m") => {}
            ("userdel", "-r") => wipe = true,
            (_, n) if !n.starts_with('-') && name.is_none() => name = Some(n.to_string()),
            _ => return Err(format!("unknown option {f}")),
        }
    }
    let name = name.ok_or("usage: useradd [-c \"Full Name\"] [-G sudo] [-P] name\n       usermod [-c \"Full Name\"] [-aG sudo] [-rG sudo] [--autologin yes|no] name\n       userdel [-r] name\n-P reads the password from the input; -r deletes the files too")?;
    match tool {
        "useradd" => {
            accounts::check_name(&name).map_err(say)?;
            let u = s.add(&name, &full.unwrap_or_default(), &new_password(stdin)?, admin == Some(true), false).map_err(say)?;
            record::change(&format!("added the account {name}{}", if admin == Some(true) { ", an administrator" } else { "" }));
            homes::attach(&u).map_err(say)?;
        }
        "userdel" => {
            let u = s.user(&name).filter(|u| u.uid >= accounts::FIRST_UID).ok_or(say(Error::NoUser))?;
            if fs::read_dir("/proc").map_err(say)?.flatten().any(|e| e.file_name().as_encoded_bytes()[0].is_ascii_digit() && e.metadata().is_ok_and(|m| m.uid() == u.uid)) { return Err(say(Error::InUse)) }
            s.remove(&name).map_err(say)?;
            record::change(&format!("removed the account {name}{}", if wipe { " and its files" } else { "" }));
            homes::detach(&u, wipe).map_err(say)?;
        }
        _ => {
            if let Some(f) = full { s.set_full(&name, &f).map_err(say)? }
            if let Some(on) = admin {
                s.set_admin(&name, on).map_err(say)?;
                record::change(&format!("{name} is {} an administrator", if on { "now" } else { "no longer" }));
            }
            match auto {
                Some(true) => { s.set_autologin(Some(&name)).map_err(say)?; record::change(&format!("{name} is logged in without a password when the computer starts")) }
                Some(false) if s.autologin().as_ref() == Some(&name) => { s.set_autologin(None).map_err(say)?; record::change(&format!("{name} has to give the password when the computer starts")) }
                _ => {}
            }
        }
    }
    unsafe { libc::sync() };
    Ok(0)
}

fn id(a: &[String]) -> R {
    let s = Store::system();
    let (opts, names): (Vec<&String>, Vec<&String>) = a.iter().partition(|x| x.starts_with('-'));
    let u = match names.first() { Some(n) => s.user(n), None => s.by_uid(unsafe { libc::geteuid() }) }.ok_or(say(Error::NoUser))?;
    // Scripts ask for one thing: -u, -g or -G, with -n for the name instead of the number.
    let o: String = opts.iter().map(|x| x.trim_start_matches('-')).collect();
    if !o.is_empty() {
        let name = o.contains('n');
        let groups: Vec<String> = s.groups(&u).into_iter().map(|g| if name { g.1.to_string() } else { g.0.to_string() }).collect();
        println!("{}", match o.replace('n', "").as_str() {
            "u" => if name { u.name.clone() } else { u.uid.to_string() },
            "g" => groups.first().cloned().unwrap_or_else(|| u.gid.to_string()),
            "G" => groups.join(" "),
            _ => return Err("usage: id [-u|-g|-G] [-n] [NAME]".into()),
        });
        return Ok(0)
    }
    let g: Vec<String> = s.groups(&u).iter().map(|g| format!("{}({})", g.0, g.1)).collect();
    println!("uid={}({}) gid={} groups={}", u.uid, u.name, g.first().cloned().unwrap_or_else(|| u.gid.to_string()), g.join(","));
    Ok(0)
}

/// The tools of this file, or None for a name it does not know.
pub fn tool(name: &str, a: &[String]) -> Option<R> {
    Some(match name {
        "login" => login(), "sudo" => sudo(a), "su" => su(a), "passwd" => passwd(a), "chkpwd" => chkpwd(),
        "useradd" | "userdel" | "usermod" => manage(name, a),
        "id" => id(a),
        "whoami" => Store::system().by_uid(unsafe { libc::geteuid() }).map(|u| { println!("{}", u.name); 0 }).ok_or(say(Error::NoUser)),
        _ => return None,
    })
}

// ---- for the desktop -------------------------------------------------------------------

pub fn set_host_name(h: &str) { unsafe { libc::sethostname(h.as_ptr().cast(), h.len() as _) }; }

/// Held while the first account is made, and by those who have to wait for that.
fn making() -> io::Result<File> {
    let f = OpenOptions::new().write(true).create(true).truncate(false).mode(0o600).open("/run/first-account")?;
    if unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX) } != 0 { return Err(io::Error::last_os_error()) }
    Ok(f)
}

/// Everything a new computer needs to know. Only works while nobody has an account.
fn create(n: &New) -> Result<(), Error> {
    let _making = making()?;
    let s = Store::system();
    accounts::check_host(&n.host)?;
    let u = s.add(&n.user, &n.full, &n.password, true, true)?;
    record::change_by(&u.name, &format!("added the account {}, the first one", u.name));
    PROVED.store(true, Ordering::Relaxed);
    s.set_host(&n.host)?;
    set_host_name(&n.host);
    s.set_defaults(&n.settings.serialize())?;
    if n.autologin { s.set_autologin(Some(&u.name))? }
    homes::adopt(&u.name)?;
    homes::attach(&u)?;
    unsafe { libc::sync() };
    Ok(())
}

/// Says whose desktop is on the screen. Only root can write it.
const PRESENT: &str = "/run/session";
/// The user who is logged in on the screen, if anybody is.
pub fn present() -> Option<User> { Store::system().user(fs::read_to_string(PRESENT).ok()?.trim()).filter(|u| u.uid >= accounts::FIRST_UID) }
/// The desktop starts over: nobody is logged in any more.
pub fn nobody_present() { let _ = fs::remove_file(PRESENT); }

/// Whether whoever enters next has given a password. If not, the computer let them in by itself.
static PROVED: AtomicBool = AtomicBool::new(false);

pub struct Host;

impl System for Host {
    fn users(&self) -> Vec<User> { Store::system().users() }
    fn host(&self) -> String { Store::system().host() }
    fn defaults(&self) -> Settings {
        let t = Store::system().defaults();
        // A computer from before there were accounts: go on with the look it had.
        Settings::parse(&if t.is_empty() { fs::read_to_string(format!("{}/.config/desktop.conf", homes::KEPT)).unwrap_or_default() } else { t })
    }
    fn autologin(&self) -> Option<String> {
        // Once per start of the computer: after logging out, or if the locked desktop dies, the password counts.
        File::create_new("/run/greeted").ok()?;
        Store::system().autologin()
    }
    fn check(&self, user: &str, password: &str) -> Result<(), Error> {
        if unsafe { libc::geteuid() } == 0 {
            let s = Store::system();
            let r = check(&s, user, password, known(&s, user), " on the screen");
            PROVED.store(r.is_ok(), Ordering::Relaxed);
            return r
        }
        let mut p = Command::new("/bin/chkpwd").stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn()?;
        if let Some(mut i) = p.stdin.take() { let _ = writeln!(i, "{}", password.replace('\n', "")); }
        let o = p.wait_with_output()?;
        if o.status.success() { Ok(()) } else { Err(Error::parse(&String::from_utf8_lossy(&o.stderr))) }
    }
    fn create(&self, n: &New) -> Result<(), Error> { create(n) }
    fn enter(&self, user: &str) -> Result<(), Error> {
        let u = Store::system().user(user).ok_or(Error::NoUser)?;
        homes::attach(&u)?;
        fs::write(PRESENT, &u.name)?;
        record::login(&u.name, if PROVED.load(Ordering::Relaxed) { "logged in on the screen" } else { "logged in on the screen without a password" });
        Ok(become_user(&u)?)
    }
}
