// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! People and groups, kept in the usual files: passwd, group and shadow.
//!
//! /etc lives in memory, so a second copy on the data partition outlives a restart. Only root can write either.
pub mod crypt;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

pub const FIRST_UID: u32 = 1000;
const LAST_UID: u32 = 59_999;
/// Members may act as root, as on Debian.
pub const ADMINS: &str = "sudo";
pub const MIN_PASSWORD: usize = 6;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct User { pub name: String, pub uid: u32, pub gid: u32, pub full: String, pub home: PathBuf, pub shell: String }

impl User {
    /// What to call this person.
    pub fn label(&self) -> &str { if self.full.is_empty() { &self.name } else { &self.full } }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error { BadName, NameTaken, BadFullName, BadHost, ShortPassword, BadPassword, WrongPassword, NoUser, LastAdmin, InUse, NotAllowed, Other(String) }

impl Error {
    const TEXTS: [(Error, &'static str); 11] = [
        (Error::BadName, "a user name starts with a letter and has only a-z, 0-9, - and _"), (Error::NameTaken, "that user name is already taken"),
        (Error::BadFullName, "the full name must not contain : or ,"), (Error::BadHost, "a computer name has only a-z, 0-9 and -"),
        (Error::ShortPassword, "the password needs at least 6 characters"), (Error::BadPassword, "the password has characters that cannot be typed"),
        (Error::WrongPassword, "wrong password"), (Error::NoUser, "no such user"), (Error::LastAdmin, "this is the only administrator"),
        (Error::InUse, "the user still has programs running"), (Error::NotAllowed, "only administrators may do that"),
    ];
    /// Recognise the message of a command, "useradd: wrong password".
    pub fn parse(s: &str) -> Error {
        let s = s.trim();
        Self::TEXTS.iter().find(|t| s.ends_with(t.1)).map_or_else(|| Error::Other(s.into()), |t| t.0.clone())
    }
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self { Error::Other(s) => f.write_str(s), e => f.write_str(Self::TEXTS.iter().find(|t| t.0 == *e).map_or("", |t| t.1)) }
    }
}
impl From<io::Error> for Error { fn from(e: io::Error) -> Self { Error::Other(e.to_string()) } }
type Res<T> = Result<T, Error>;

pub fn check_name(s: &str) -> Res<()> {
    let ok = s.len() <= 32 && s.starts_with(|c: char| c.is_ascii_lowercase() || c == '_') && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-');
    if ok { Ok(()) } else { Err(Error::BadName) }
}
pub fn check_full(s: &str) -> Res<()> { if s.chars().count() <= 64 && !s.chars().any(|c| c.is_control() || c == ':' || c == ',') { Ok(()) } else { Err(Error::BadFullName) } }
pub fn check_host(s: &str) -> Res<()> {
    let ok = (1..=63).contains(&s.len()) && !s.starts_with('-') && !s.ends_with('-') && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    if ok { Ok(()) } else { Err(Error::BadHost) }
}
pub fn check_password(s: &str) -> Res<()> {
    if s.chars().any(char::is_control) || s.len() > 256 { Err(Error::BadPassword) } else if s.chars().count() < MIN_PASSWORD { Err(Error::ShortPassword) } else { Ok(()) }
}

/// A user name to offer for "Budi Santoso": "budi".
pub fn suggest(full: &str) -> String {
    let plain = |c: char| match c {
        'à'..='å' => 'a', 'ç' => 'c', 'è'..='ë' => 'e', 'ì'..='ï' => 'i', 'ñ' => 'n', 'ò'..='ö' | 'ø' => 'o', 'ù'..='ü' => 'u', 'ý' | 'ÿ' => 'y', c => c,
    };
    let clean = |w: &str| w.to_lowercase().chars().map(plain).filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit()).take(32).collect::<String>();
    full.split_whitespace().map(clean).map(|w| w.trim_start_matches(|c: char| c.is_ascii_digit()).to_string()).find(|w| !w.is_empty()).unwrap_or_default()
}

/// Where the files are: the live ones, and the copy that is kept, if there is anything to keep it on.
#[derive(Clone)]
pub struct Store { pub etc: PathBuf, pub keep: Option<PathBuf> }

const FILES: [(&str, u32, &str); 5] = [
    ("passwd", 0o644, "root:x:0:0:root:/root:/bin/sh\nnobody:x:65534:65534:nobody:/:/bin/false\n"),
    ("group", 0o644, "root:x:0:\nsudo:x:27:\nnogroup:x:65534:\n"),
    ("shadow", 0o600, "root:*::0:99999:7:::\nnobody:*::0:99999:7:::\n"),
    ("hostname", 0o644, "sigeros\n"),
    ("autologin", 0o644, ""),
];

fn write(path: &Path, mode: u32, data: &str) -> io::Result<()> {
    if let Some(d) = path.parent() { fs::create_dir_all(d)? }
    let mut tmp = path.as_os_str().to_os_string();
    tmp.push("-");
    // Never readable by others, not even for a moment.
    let mut f = fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&tmp)?;
    f.write_all(data.as_bytes())?;
    // FAT has no modes to set; the kept copy is out of reach as a whole.
    let _ = f.set_permissions(fs::Permissions::from_mode(mode));
    f.sync_all()?;
    fs::rename(&tmp, path)
}

fn noise() -> io::Result<[u8; 16]> { let mut b = [0; 16]; File::open("/dev/urandom")?.read_exact(&mut b)?; Ok(b) }

/// The lines of a file, split into fields.
type Table = Vec<Vec<String>>;
fn field(t: &Table, name: &str, i: usize) -> Option<String> { t.iter().find(|r| r[0] == name).and_then(|r| r.get(i)).cloned() }

impl Store {
    /// The files of this system. The paths are fixed: a program that runs as root must not let its caller choose them.
    pub fn system() -> Store { Store { etc: "/etc".into(), keep: Path::new("/data/home").is_dir().then(|| "/data/etc".into()) } }

    fn text(&self, name: &str) -> String { fs::read_to_string(self.etc.join(name)).unwrap_or_default() }
    fn table(&self, name: &str) -> Table { self.text(name).lines().filter(|l| !l.trim().is_empty()).map(|l| l.split(':').map(String::from).collect()).collect() }
    /// The kept copy goes first: what is in use must never be newer than what a restart brings back.
    fn put(&self, name: &str, data: &str) -> Res<()> {
        let mode = FILES.iter().find(|f| f.0 == name).map_or(0o644, |f| f.1);
        for d in self.keep.iter().chain([&self.etc]) { write(&d.join(name), mode, data).map_err(|e| Error::Other(format!("{}: {e}", d.join(name).display())))? }
        Ok(())
    }
    fn put_table(&self, name: &str, t: &Table) -> Res<()> { self.put(name, &t.iter().map(|r| r.join(":") + "\n").collect::<String>()) }
    /// One change at a time, also between programs.
    fn lock(&self) -> Res<File> {
        let f = fs::OpenOptions::new().create(true).truncate(false).write(true).mode(0o600).open(self.etc.join(".pwd.lock"))?;
        f.lock()?;
        Ok(f)
    }

    /// At the start of the system: bring back what was kept, and fill in what is missing.
    pub fn restore(&self) -> Res<()> {
        fs::create_dir_all(&self.etc)?;
        for (name, mode, first) in FILES {
            let kept = self.keep.as_ref().and_then(|k| fs::read_to_string(k.join(name)).ok()).filter(|t| !t.trim().is_empty() || first.is_empty());
            write(&self.etc.join(name), mode, kept.as_deref().unwrap_or(first))?;
        }
        Ok(())
    }

    fn everyone(&self) -> Vec<User> {
        self.table("passwd").into_iter().filter_map(|r| {
            let [name, _, uid, gid, gecos, home, shell] = <[String; 7]>::try_from(r).ok()?;
            Some(User { uid: uid.parse().ok()?, gid: gid.parse().ok()?, full: gecos.split(',').next().unwrap_or("").into(), name, home: home.into(), shell })
        }).collect()
    }
    /// The people who use this computer, not the accounts the system needs for itself.
    pub fn users(&self) -> Vec<User> { self.everyone().into_iter().filter(|u| (FIRST_UID..=LAST_UID).contains(&u.uid)).collect() }
    pub fn user(&self, name: &str) -> Option<User> { self.everyone().into_iter().find(|u| u.name == name) }
    pub fn by_uid(&self, uid: u32) -> Option<User> { self.everyone().into_iter().find(|u| u.uid == uid) }

    /// (gid, name) of every group the user is in, their own first.
    pub fn groups(&self, u: &User) -> Vec<(u32, String)> {
        let mut v: Vec<(u32, String)> = self.table("group").into_iter().filter_map(|r| {
            let gid = r.get(2)?.parse().ok()?;
            (gid == u.gid || r.get(3)?.split(',').any(|m| m == u.name)).then(|| (gid, r[0].clone()))
        }).collect();
        v.sort_by_key(|g| g.0 != u.gid);
        v
    }
    pub fn is_admin(&self, name: &str) -> bool { self.admins().iter().any(|m| m == name) }
    fn admins(&self) -> Vec<String> { field(&self.table("group"), ADMINS, 3).unwrap_or_default().split(',').filter(|m| !m.is_empty()).map(String::from).collect() }

    pub fn verify(&self, name: &str, password: &str) -> Res<()> {
        let stored = field(&self.table("shadow"), name, 1).filter(|h| h.starts_with("$6$"));
        // An unknown or locked name takes as long as a wrong password.
        let (stored, real) = match stored { Some(h) => (h, true), None => (crypt::hash("", [0; 16]), false) };
        if crypt::verify(password, &stored) && real { Ok(()) } else { Err(Error::WrongPassword) }
    }

    /// `first`: only if nobody has an account yet. That one has to be an administrator.
    pub fn add(&self, name: &str, full: &str, password: &str, admin: bool, first: bool) -> Res<User> {
        let full = full.trim();
        check_name(name)?; check_full(full)?; check_password(password)?;
        let hash = crypt::hash(password, noise()?);
        let _l = self.lock()?;
        let (mut passwd, mut group, mut shadow) = (self.table("passwd"), self.table("group"), self.table("shadow"));
        let people = self.users();
        if first && !people.is_empty() { return Err(Error::NotAllowed) }
        if [&passwd, &group, &shadow].iter().any(|t| t.iter().any(|r| r[0] == name)) { return Err(Error::NameTaken) }
        let used = |id: u32| [&passwd, &group].iter().any(|t| t.iter().any(|r| r.get(2).and_then(|n| n.parse().ok()) == Some(id)));
        let uid = (FIRST_UID..=LAST_UID).find(|id| !used(*id)).ok_or_else(|| Error::Other("no user numbers left".into()))?;
        let row = |s: &str| s.split(':').map(String::from).collect::<Vec<_>>();
        passwd.push(row(&format!("{name}:x:{uid}:{uid}:{full}:/home/{name}:/bin/sh")));
        group.push(row(&format!("{name}:x:{uid}:")));
        shadow.push(row(&format!("{name}:{hash}:{}:0:99999:7:::", today())));
        if admin || people.is_empty() { if let Some(g) = group.iter_mut().find(|r| r[0] == ADMINS) { join(g, name) } }
        // passwd is last: an account exists once it is in there, and by then the rest of it does too.
        self.put_table("shadow", &shadow)?;
        self.put_table("group", &group)?;
        self.put_table("passwd", &passwd)?;
        self.user(name).ok_or(Error::NoUser)
    }

    fn person(&self, name: &str) -> Res<User> { self.users().into_iter().find(|u| u.name == name).ok_or(Error::NoUser) }

    pub fn remove(&self, name: &str) -> Res<()> {
        let _l = self.lock()?;
        self.person(name)?;
        if self.admins() == [name] && self.users().len() > 1 { return Err(Error::LastAdmin) }
        if self.users().len() == 1 { return Err(Error::LastAdmin) }
        if self.autologin().as_deref() == Some(name) { self.put("autologin", "")? }
        for f in ["passwd", "shadow", "group"] {
            let mut t = self.table(f);
            t.retain(|r| r[0] != name);
            if f == "group" { for g in &mut t { leave(g, name) } }
            self.put_table(f, &t)?;
        }
        Ok(())
    }

    pub fn set_password(&self, name: &str, password: &str) -> Res<()> {
        check_password(password)?;
        let hash = crypt::hash(password, noise()?);
        let _l = self.lock()?;
        self.person(name)?;
        let mut t = self.table("shadow");
        let r = t.iter_mut().find(|r| r[0] == name && r.len() > 2).ok_or(Error::NoUser)?;
        r[1] = hash;
        r[2] = today().to_string();
        self.put_table("shadow", &t)
    }

    pub fn set_full(&self, name: &str, full: &str) -> Res<()> {
        check_full(full.trim())?;
        let _l = self.lock()?;
        self.person(name)?;
        let mut t = self.table("passwd");
        for r in t.iter_mut().filter(|r| r[0] == name && r.len() == 7) { r[4] = full.trim().into() }
        self.put_table("passwd", &t)
    }

    pub fn set_admin(&self, name: &str, on: bool) -> Res<()> {
        let _l = self.lock()?;
        self.person(name)?;
        if !on && self.admins() == [name] { return Err(Error::LastAdmin) }
        let mut t = self.table("group");
        let g = t.iter_mut().find(|r| r[0] == ADMINS).ok_or(Error::NoUser)?;
        if on { join(g, name) } else { leave(g, name) }
        self.put_table("group", &t)
    }

    /// Who is let in without a password when the computer starts.
    pub fn autologin(&self) -> Option<String> { let t = self.text("autologin").trim().to_string(); self.person(&t).ok().map(|u| u.name) }
    pub fn set_autologin(&self, name: Option<&str>) -> Res<()> {
        let _l = self.lock()?;
        if let Some(n) = name { self.person(n)?; }
        self.put("autologin", &name.map_or(String::new(), |n| format!("{n}\n")))
    }

    pub fn host(&self) -> String { self.text("hostname").trim().to_string() }
    pub fn set_host(&self, h: &str) -> Res<()> { check_host(h)?; self.put("hostname", &format!("{h}\n")) }

    /// The look and language of whoever has not chosen their own, the login screen included.
    pub fn set_defaults(&self, conf: &str) -> Res<()> { self.put("desktop.conf", conf) }
    pub fn defaults(&self) -> String { self.text("desktop.conf") }
}

fn join(g: &mut Vec<String>, name: &str) {
    g.resize(4, String::new());
    if !g[3].split(',').any(|m| m == name) { if !g[3].is_empty() { g[3].push(',') } g[3].push_str(name) }
}
fn leave(g: &mut [String], name: &str) { if let Some(m) = g.get_mut(3) { *m = m.split(',').filter(|m| !m.is_empty() && *m != name).collect::<Vec<_>>().join(",") } }
fn today() -> u64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() / 86400) }

#[cfg(test)]
mod tests {
    use super::*;
    fn store(name: &str) -> (Store, PathBuf) {
        let d = std::env::temp_dir().join(format!("sigeros-acc-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        let s = Store { etc: d.join("etc"), keep: Some(d.join("data/etc")) };
        s.restore().unwrap();
        (s, d)
    }
    #[test] fn a_household() {
        let (s, d) = store("house");
        assert!(s.users().is_empty());
        assert_eq!(s.verify("root", ""), Err(Error::WrongPassword), "root has no password and cannot log in");
        let budi = s.add("budi", " Budi Santoso ", "rahasia", false, true).unwrap();
        assert_eq!((budi.uid, budi.label(), budi.home.to_str().unwrap()), (1000, "Budi Santoso", "/home/budi"));
        assert!(s.is_admin("budi"), "the first account always is an administrator");
        assert_eq!(s.add("lain", "", "rahasia", true, true), Err(Error::NotAllowed), "the wizard runs once");
        let sari = s.add("sari", "", "kopi-susu", false, false).unwrap();
        assert_eq!((sari.uid, sari.label(), s.is_admin("sari")), (1001, "sari", false));
        assert_eq!(s.add("sari", "", "kopi-susu", false, false), Err(Error::NameTaken));
        assert_eq!(s.add("sudo", "", "kopi-susu", false, false), Err(Error::NameTaken), "a group of that name would make them an administrator");
        assert_eq!(s.add("root", "", "kopi-susu", false, false), Err(Error::NameTaken));
        assert_eq!(s.groups(&budi), [(1000, "budi".into()), (27, "sudo".into())]);
        assert_eq!((s.verify("sari", "kopi-susu"), s.verify("sari", "kopi"), s.verify("siapa", "x")), (Ok(()), Err(Error::WrongPassword), Err(Error::WrongPassword)));
        assert_eq!((s.set_admin("budi", false), s.remove("budi")), (Err(Error::LastAdmin), Err(Error::LastAdmin)));
        s.set_admin("sari", true).unwrap();
        s.set_admin("sari", true).unwrap();
        s.set_autologin(Some("budi")).unwrap();
        s.set_password("sari", "teh manis").unwrap();
        s.set_full("sari", "Sari Dewi").unwrap();
        // A restart: /etc is empty again.
        fs::remove_dir_all(&s.etc).unwrap();
        s.restore().unwrap();
        assert_eq!((s.verify("sari", "teh manis"), s.user("sari").unwrap().full.as_str(), s.autologin().as_deref()), (Ok(()), "Sari Dewi", Some("budi")));
        assert_eq!(fs::metadata(s.etc.join("shadow")).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(fs::metadata(s.etc.join("passwd")).unwrap().permissions().mode() & 0o777, 0o644);
        s.remove("budi").unwrap();
        assert_eq!((s.autologin(), s.users().len(), s.is_admin("budi"), s.verify("budi", "rahasia").is_err()), (None, 1, false, true));
        assert_eq!((s.remove("sari"), s.remove("root")), (Err(Error::LastAdmin), Err(Error::NoUser)));
        assert_eq!(s.set_password("root", "rahasia"), Err(Error::NoUser));
        fs::remove_dir_all(d).unwrap();
    }
    #[test] fn nothing_can_be_smuggled_in() {
        let (s, d) = store("smuggle");
        for n in ["", "Budi", "1budi", "bu di", "a:b", "x\ny", "../x", "-r", "é", &"a".repeat(33)] { assert_eq!(s.add(n, "", "rahasia", false, false), Err(Error::BadName), "{n:?}") }
        for f in ["a:0:0", "x\nroot2:x:0:0", "a,b"] { assert_eq!(s.add("ok", f, "rahasia", false, false), Err(Error::BadFullName), "{f:?}") }
        assert_eq!((s.add("ok", "", "abc", false, false), s.add("ok", "", "abcdef\n", false, false)), (Err(Error::ShortPassword), Err(Error::BadPassword)));
        for h in ["", "-a", "a-", "a.b", "A", "a b"] { assert_eq!(s.set_host(h), Err(Error::BadHost), "{h:?}") }
        assert!(s.users().is_empty());
        fs::remove_dir_all(d).unwrap();
    }
    #[test] fn suggestions() {
        for (f, n) in [("Budi Santoso", "budi"), ("  Élodie Ño", "elodie"), ("O'Brien", "obrien"), ("3 Joko", "joko"), ("王", ""), ("", "")] { assert_eq!(suggest(f), n); assert!(n.is_empty() || check_name(n).is_ok()) }
    }
    #[test] fn errors_survive_a_pipe() { for (e, _) in Error::TEXTS { assert_eq!(Error::parse(&format!("sudo: {e}\n")), e) } assert_eq!(Error::parse("x: y"), Error::Other("x: y".into())) }
}
