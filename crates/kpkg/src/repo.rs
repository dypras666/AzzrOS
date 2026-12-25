// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! Package indexes in the format of Debian: Armbian's, and ours in the same form.
use crate::{hex, pgp};
use sha2::{Digest, Sha256};

pub const INDEX: &str = "main/binary-arm64/Packages.gz";
pub const SUITE: &str = "dists/trixie";
/// Tried in order. They need not be trusted, only reachable without HTTPS: everything is checked against the signature.
pub const MIRRORS: [&str; 4] = ["http://apt.armbian.com", "http://mirrors.dotsrc.org/armbian-apt", "http://mirror.twds.com.tw/armbian-apt", "http://armbian.tnahosting.net/apt"];
pub const BRANCHES: [&str; 2] = ["current", "edge"];
/// The suite of the App Store.
pub const STORE_SUITE: &str = "dists/store";

#[derive(Clone, Debug, PartialEq)]
pub struct Package { pub release: String, pub package: String, pub path: String, pub size: u64, pub sha256: String }

/// The package that holds everything of ours, and the suite it is published in.
pub const SYSTEM: &str = "sigeros-system";
pub const SYSTEM_SUITE: &str = "dists/stable";
/// How long computers accept a signed list of system versions. Whoever sits between a computer and the server can go on
/// sending an old list and so hide a repair, but no longer than this. The list has to be signed again before then.
pub const VALID_DAYS: u64 = 60;
/// What a system package is about, most urgent first.
pub const KINDS: [&str; 3] = ["security", "patch", "feature"];

/// A system package: `release` is its version. `build` is when it was made, in seconds since 1970.
#[derive(Clone, Debug, PartialEq)]
pub struct Release { pub package: Package, pub build: u64, pub kind: String, pub notes: Vec<String> }

/// "6.18.70-current-arm64" -> [6, 18, 70]
pub fn numbers(v: &str) -> Vec<u32> { v.split('-').next().unwrap_or("").split('.').map_while(|p| p.parse().ok()).collect() }

/// Size and SHA-256 of the arm64 index, according to an InRelease file signed with `key`.
pub fn index_of(inrelease: &str, key: &str) -> Result<(u64, String), String> {
    let t = pgp::verified(inrelease, key)?;
    t.lines().skip_while(|l| *l != "SHA256:").skip(1).take_while(|l| l.starts_with(' ')).find_map(|l| {
        let mut w = l.split_whitespace();
        let (h, n) = (w.next()?, w.next()?);
        (w.next()? == INDEX).then_some(())?;
        Some((n.parse().ok()?, h.to_string()))
    }).ok_or_else(|| "the package index is not listed".into())
}

pub const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// "Fri, 26 Dec 2025 05:00:00 UTC", as these files write a time, in seconds since 1970.
pub fn seconds(date: &str) -> Option<u64> {
    let w: Vec<&str> = date.split_whitespace().collect();
    let [_, day, month, year, time, "UTC"] = w[..] else { return None };
    let (d, m, y) = (day.parse::<u64>().ok()?, MONTHS.iter().position(|x| *x == month)? as u64 + 1, year.parse::<u64>().ok()?);
    let t = time.split(':').map(|p| p.parse().ok()).collect::<Option<Vec<u64>>>()?;
    let [h, min, s] = t[..] else { return None };
    if !(1..=31).contains(&d) || !(1970..=9999).contains(&y) || h > 23 || min > 59 || s > 60 { return None }
    // Years are counted from March, so that the leap day is the last.
    let (y, m) = if m > 2 { (y, m - 3) } else { (y - 1, m + 9) };
    let days = 365 * y + y / 4 - y / 100 + y / 400 + (153 * m + 2) / 5 + d - 1 - 719468;
    Some(days * 86400 + h * 3600 + min * 60 + s)
}

/// Refuses a list of system versions whose time is over. One that does not say how long it is valid is refused too.
/// A clock that is behind does no harm: at worst a list counts as valid for longer.
pub fn in_time(inrelease: &str, key: &str, now: u64) -> Result<(), String> {
    let t = pgp::verified(inrelease, key)?;
    let until = field(&t, "Valid-Until").ok_or("the list of updates does not say how long it is valid")?;
    if now <= seconds(until).ok_or("the list of updates has an unreadable date")? { Ok(()) } else { Err(format!("the list of updates was only valid until {until}")) }
}

pub fn check(data: &[u8], sha256: &str) -> Result<(), String> { if hex(&Sha256::digest(data)) == sha256 { Ok(()) } else { Err("contents do not match the signed index".into()) } }

pub fn unzip(gz: &[u8]) -> Result<String, String> {
    let bad = || "the package index is damaged".to_string();
    if gz.get(..3) != Some(&[0x1f, 0x8b, 8]) { return Err(bad()) }
    let f = gz[3];
    let mut at = 10;
    if f & 4 != 0 { at += 2 + u16::from_le_bytes([*gz.get(at).ok_or_else(bad)?, *gz.get(at + 1).ok_or_else(bad)?]) as usize }
    for bit in [8, 16] { if f & bit != 0 { at += gz.get(at..).and_then(|r| r.iter().position(|b| *b == 0)).ok_or_else(bad)? + 1 } }
    if f & 2 != 0 { at += 2 }
    let out = miniz_oxide::inflate::decompress_to_vec_with_limit(gz.get(at..).ok_or_else(bad)?, 64 << 20).map_err(|_| bad())?;
    String::from_utf8(out).map_err(|_| bad())
}

fn field<'a>(entry: &'a str, k: &str) -> Option<&'a str> { entry.lines().find_map(|l| l.strip_prefix(k)?.strip_prefix(": ")) }

/// The part every kind of package has. Odd characters in names must not reach a file name.
fn package(e: &str, release: &str) -> Option<Package> {
    let get = |k| field(e, k);
    if !release.bytes().all(|b| b.is_ascii_alphanumeric() || b"-._".contains(&b)) || release.is_empty() || release.len() > 60 { return None }
    let p = Package { release: release.into(), package: get("Version")?.into(), path: get("Filename")?.into(), size: get("Size")?.parse().ok()?, sha256: get("SHA256")?.into() };
    (p.sha256.len() == 64 && p.sha256.bytes().all(|b| b.is_ascii_hexdigit()) && p.path.starts_with("pool/") && !p.path.contains(char::is_whitespace)).then_some(p)
}

/// The newest released kernel of a branch.
pub fn newest(index: &str, branch: &str) -> Result<Package, String> {
    let name = format!("linux-image-{branch}-arm64");
    index.split("\n\n").filter(|e| field(e, "Package") == Some(&name)).filter_map(|e| {
        let release = field(e, "Armbian-Kernel-Version-Family")?;
        // Test versions are for people who ask for them by name.
        if release.contains("-rc") { None } else { package(e, release) }
    }).max_by_key(|p| (numbers(&p.release), numbers(&p.package))).ok_or_else(|| format!("no kernel found in branch {branch}"))
}

/// The newest version of the system.
pub fn newest_system(index: &str) -> Result<Release, String> {
    index.split("\n\n").filter(|e| field(e, "Package") == Some(SYSTEM)).filter_map(|e| {
        let kind = field(e, "SigerOS-Kind").filter(|k| KINDS.contains(k)).unwrap_or("feature").to_string();
        // Lines that start with a space continue the field above them; a dot stands for an empty line.
        let notes = e.lines().skip_while(|l| !l.starts_with("Description:")).skip(1).take_while(|l| l.starts_with(' ')).map(|l| l.trim().to_string()).filter(|l| l != ".").collect();
        Some(Release { package: package(e, field(e, "Version")?)?, build: field(e, "SigerOS-Build")?.parse().ok()?, kind, notes })
    }).max_by_key(|r| (numbers(&r.package.release), r.build)).ok_or_else(|| "no system package found".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn index_entry() { let (n, h) = index_of(include_str!("../tests/InRelease"), pgp::ARMBIAN).unwrap(); assert_eq!((n, h.as_str()), (991956, "d05e454712ac79a699a0366b906cdb3d958658e5d063d9afee7773e991e231f7")) }
    #[test] fn picks_the_newest() {
        let e = |v: &str, p: &str| format!("Package: linux-image-edge-arm64\nVersion: {p}\nArmbian-Kernel-Version-Family: {v}-edge-arm64\nFilename: pool/x\nSize: 5\nSHA256: {}\n", "a".repeat(64));
        let t = [e("7.3.9", "26.11.9"), e("7.3.10", "26.11.10"), e("7.4.0-rc1", "26.12.1"), e("6.19.1", "26.2.1"), e("7.9/../x", "27.1.1")].join("\n");
        assert_eq!(newest(&t, "edge").unwrap().release, "7.3.10-edge-arm64");
        assert!(newest(&t, "current").is_err());
    }
    #[test] fn system_entry() {
        let e = |v: &str, more: &str| format!("Package: sigeros-system\nVersion: {v}\nSigerOS-Build: 5\nFilename: pool/x\nSize: 5\nSHA256: {}\n{more}", "a".repeat(64));
        let t = [e("0.2.9", ""), e("0.2.10", "SigerOS-Kind: patch\nDescription: SigerOS\n Fixes one thing.\n .\n And another.\nHomepage: x\n"), e("0.3/..", "")].join("\n");
        let r = newest_system(&t).unwrap();
        assert_eq!((r.package.release.as_str(), r.build, r.kind.as_str(), r.notes), ("0.2.10", 5, "patch", vec!["Fixes one thing.".to_string(), "And another.".into()]));
        assert!(newest_system("Package: other\n").is_err());
    }
    #[test] fn dates() {
        for (d, s) in [("Thu, 01 Jan 1970 00:00:00 UTC", 0), ("Thu, 29 Feb 2024 23:59:59 UTC", 1_709_251_199), ("Fri, 01 Mar 2024 00:00:00 UTC", 1_709_251_200), ("Fri, 26 Dec 2025 05:00:00 UTC", 1_766_725_200)] { assert_eq!(seconds(d), Some(s), "{d}") }
        for d in ["", "Fri, 26 Dec 2025 05:00:00", "Fri, 26 Dec 2025 05:00:00 WIB", "Fri, 26 Des 2025 05:00:00 UTC", "Fri, 00 Dec 2025 05:00:00 UTC", "Fri, 26 Dec 1969 05:00:00 UTC", "Fri, 26 Dec 99999999999 05:00:00 UTC", "Fri, 26 Dec 2025 24:00:00 UTC", "Fri, 26 Dec 2025 05:00 UTC"] { assert_eq!(seconds(d), None, "{d}") }
        // Armbian's list has no such date, and only ours has to.
        assert!(in_time(include_str!("../tests/InRelease"), pgp::ARMBIAN, 0).unwrap_err().contains("how long"));
    }
    #[test] fn order() { assert!(numbers("6.18.70-current-arm64") > numbers("6.18.9") && numbers("7.0.1") > numbers("6.99.9")) }
}
