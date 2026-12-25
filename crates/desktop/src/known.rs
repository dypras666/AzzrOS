// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! Computers visited before. Windows signs its own certificates, so no authority can vouch for them:
//! the first one seen is remembered instead, and a different one later is reported. Lines are "host fingerprint".
use crate::app::{home, write_atomic};
use std::io;
use std::path::Path;

pub fn file() -> String { home().join(".config/known_hosts").to_string_lossy().into_owned() }

/// Whether this is the computer from last time. A new one is remembered.
pub fn check(file: &str, host: &str, print: &str) -> bool {
    let known = std::fs::read_to_string(file).unwrap_or_default();
    match known.lines().filter_map(|l| l.rsplit_once(' ')).find(|(h, _)| *h == host) {
        Some((_, p)) => p == print,
        None => {
            // Not being able to remember it is no reason to refuse.
            if let Err(e) = write_atomic(Path::new(file), format!("{known}{host} {print}\n").as_bytes()) { eprintln!("{file}: {e}") }
            true
        }
    }
}
pub fn forget(file: &str, host: &str) -> io::Result<()> {
    let known = std::fs::read_to_string(file)?;
    let left: String = known.lines().filter(|l| l.rsplit_once(' ').is_none_or(|(h, _)| h != host)).map(|l| format!("{l}\n")).collect();
    write_atomic(Path::new(file), left.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn identities_are_remembered() {
        let f = std::env::temp_dir().join(format!("sigeros-known-{}", std::process::id()));
        let f = f.to_str().unwrap();
        let _ = std::fs::remove_file(f);
        assert!(check(f, "pc", "one") && check(f, "other", "two") && check(f, "pc", "one"));
        assert!(!check(f, "pc", "two"));
        forget(f, "pc").unwrap();
        assert!(check(f, "pc", "two") && check(f, "other", "two"));
        std::fs::remove_file(f).unwrap();
    }
}
