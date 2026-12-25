// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! Loads kernel drivers for the hardware that is present.
use crate::glob;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::os::fd::AsRawFd;
use std::path::Path;
use std::sync::Mutex;

const DIR: &str = "/lib/modules";

pub struct Modules { deps: HashMap<String, Vec<String>>, alias: Vec<(String, String)>, tried: Mutex<HashSet<String>> }

impl Modules {
    /// `dep`: "name dep dep…" with dependencies in loading order; `alias`: "pattern name".
    pub fn load() -> Self {
        let deps = fs::read_to_string(format!("{DIR}/dep")).unwrap_or_default().lines().filter_map(|l| {
            let mut w = l.split(' ').map(String::from);
            Some((w.next()?, w.collect()))
        }).collect();
        let alias = fs::read_to_string(format!("{DIR}/alias")).unwrap_or_default().lines().filter_map(|l| l.rsplit_once(' ')).map(|(a, b)| (a.into(), b.into())).collect();
        Modules { deps, alias, tried: Mutex::default() }
    }
    pub fn insert(&self, name: &str) -> bool {
        let Some(deps) = self.deps.get(name) else { return false };
        for n in deps.iter().map(String::as_str).chain([name]) {
            if !self.tried.lock().map(|mut t| t.insert(n.to_string())).unwrap_or(false) { continue }
            let Ok(f) = fs::File::open(format!("{DIR}/{n}.ko")) else { continue };
            let r = unsafe { libc::syscall(libc::SYS_finit_module, f.as_raw_fd(), c"".as_ptr(), 0) };
            let e = std::io::Error::last_os_error();
            if r != 0 && e.raw_os_error() != Some(libc::EEXIST) { eprintln!("module {n}: {e}") }
        }
        true
    }
    pub fn for_device(&self, modalias: &str) {
        for (p, m) in &self.alias { if glob::matches(p.as_bytes(), modalias.as_bytes()) { self.insert(m); } }
    }
    /// Go through everything under /sys/devices; drivers can reveal more devices, so repeat until quiet.
    pub fn coldplug(&self) {
        let mut seen = HashSet::new();
        for _ in 0..6 {
            let n = seen.len();
            let mut found = vec![];
            walk(Path::new("/sys/devices"), &mut found, 0);
            for a in found { if seen.insert(a.clone()) { self.for_device(&a) } }
            if seen.len() == n { break }
        }
    }
}

fn walk(d: &Path, out: &mut Vec<String>, depth: u32) {
    if depth > 24 { return }
    for e in fs::read_dir(d).into_iter().flatten().flatten() {
        let Ok(t) = e.file_type() else { continue };
        if t.is_dir() { walk(&e.path(), out, depth + 1) }
        else if e.file_name() == "modalias" { if let Ok(s) = fs::read_to_string(e.path()) { out.push(s.trim().to_string()) } }
    }
}

/// Kernel hot-plug messages; open it before `coldplug` so nothing falls in between.
pub struct Uevents(i32);
impl Uevents {
    pub fn open() -> Option<Self> {
        unsafe {
            let fd = libc::socket(libc::AF_NETLINK, libc::SOCK_DGRAM | libc::SOCK_CLOEXEC, 15);
            let mut a: libc::sockaddr_nl = std::mem::zeroed();
            a.nl_family = libc::AF_NETLINK as _;
            a.nl_groups = 1;
            (fd >= 0 && libc::bind(fd, (&a as *const libc::sockaddr_nl).cast(), size_of_val(&a) as _) == 0).then_some(Uevents(fd))
        }
    }
    pub fn follow(self, m: &Modules) {
        let mut buf = [0u8; 8192];
        loop {
            let n = unsafe { libc::recv(self.0, buf.as_mut_ptr().cast(), buf.len(), 0) };
            if n < 0 { std::thread::sleep(std::time::Duration::from_millis(200)); continue }
            let msg = String::from_utf8_lossy(&buf[..n as usize]).into_owned();
            let get = |k: &str| msg.split('\0').find_map(|l| l.strip_prefix(k)).map(String::from);
            if get("ACTION=").as_deref() == Some("add") { if let Some(a) = get("MODALIAS=") { m.for_device(&a) } }
        }
    }
}
