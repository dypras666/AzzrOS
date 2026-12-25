// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! Publishes a version of the system: makes a Debian package of it and keeps a package index in the form apt uses.
//! The result is a directory of plain files that any web server can offer. RSA itself is left to openssl.
use kpkg::repo::{self, numbers, INDEX, KINDS, MONTHS, SYSTEM, SYSTEM_SUITE, VALID_DAYS};
use kpkg::sha2::{Digest, Sha256, Sha512};
use kpkg::{hex, pgp};
use std::error::Error;
use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

type Res<T> = Result<T, Box<dyn Error>>;

fn openssl(args: &[&str], input: &[u8]) -> Res<Vec<u8>> {
    let mut p = Command::new("openssl").args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().map_err(|e| format!("openssl: {e}"))?;
    p.stdin.take().ok_or("openssl takes no input")?.write_all(input)?;
    let o = p.wait_with_output()?;
    if o.status.success() { Ok(o.stdout) } else { Err("openssl failed".into()) }
}

fn mpi(n: &[u8]) -> Vec<u8> {
    let n = &n[n.iter().position(|b| *b != 0).unwrap_or(n.len())..];
    let bits = n.first().map_or(0, |b| n.len() * 8 - b.leading_zeros() as usize) as u16;
    [&bits.to_be_bytes()[..], n].concat()
}

/// An OpenPGP packet, always with a four-byte length.
fn packet(tag: u8, d: &[u8]) -> Vec<u8> { [&[0xc0 | tag, 255][..], &(d.len() as u32).to_be_bytes(), d].concat() }

fn armour(what: &str, d: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut b = String::new();
    for c in d.chunks(3) {
        let v = c.iter().fold(0u32, |a, x| a << 8 | *x as u32) << (8 * (3 - c.len()));
        for i in 0..4 { b.push(if i <= c.len() { A[(v >> (18 - 6 * i) & 63) as usize] as char } else { '=' }) }
    }
    let lines: String = b.as_bytes().chunks(64).map(|l| String::from_utf8_lossy(l) + "\n").collect();
    // The checksum OpenPGP asks for.
    let crc = d.iter().fold(0xb704ceu32, |c, x| (0..8).fold(c ^ (*x as u32) << 16, |c, _| if c << 1 & 0x1000000 != 0 { c << 1 ^ 0x1864cfb } else { c << 1 })) & 0xffffff;
    let sum: String = (0..4).map(|i| A[(crc >> (18 - 6 * i) & 63) as usize] as char).collect();
    format!("-----BEGIN PGP {what}-----\n\n{lines}={sum}\n-----END PGP {what}-----\n")
}

/// The public half of an RSA key as an OpenPGP key.
fn public(private: &str) -> Res<String> {
    let out = String::from_utf8(openssl(&["rsa", "-in", private, "-noout", "-modulus"], b"")?)?;
    let n = out.trim().strip_prefix("Modulus=").ok_or("this is not an RSA key")?;
    let n = (0..n.len() / 2).map(|i| u8::from_str_radix(&n[2 * i..2 * i + 2], 16)).collect::<Result<Vec<u8>, _>>()?;
    if n.len() < 256 { return Err("the key is too short; use at least 2048 bits".into()) }
    Ok(armour("PUBLIC KEY BLOCK", &packet(6, &[&[4, 0, 0, 0, 1, 1][..], &mpi(&n), &mpi(&[1, 0, 1])].concat())))
}

/// `text` clear-signed, checked with the same code that will check it on every computer.
fn sign(text: &str, private: &str, now: u32) -> Res<String> {
    let text = text.trim_end();
    if text.lines().any(|l| l.starts_with('-') || l.ends_with([' ', '\t'])) { return Err("the text would need escaping".into()) }
    // Version 4, text, RSA, SHA-512; the one signed detail is the time.
    let head = [&[4, 1, 1, 10, 0, 6, 5, 2][..], &now.to_be_bytes()].concat();
    let data = [text.lines().collect::<Vec<_>>().join("\r\n").as_bytes(), &head, &[4, 0xff], &(head.len() as u32).to_be_bytes()].concat();
    let sig = openssl(&["dgst", "-sha512", "-sign", private], &data)?;
    let body = [&head[..], &[0, 0], &Sha512::digest(&data)[..2], &mpi(&sig)].concat();
    let out = format!("-----BEGIN PGP SIGNED MESSAGE-----\nHash: SHA512\n\n{text}\n{}", armour("SIGNATURE", &packet(2, &body)));
    if pgp::verified(&out, &public(private)?)? != text { return Err("the signature does not check out".into()) }
    Ok(out)
}

fn tar(files: &[(&str, u32, &[u8])], now: u64) -> Vec<u8> {
    let mut out = vec![];
    for (name, mode, data) in files {
        let mut h = [0u8; 512];
        let mut put = |at: usize, s: &str| h[at..at + s.len()].copy_from_slice(s.as_bytes());
        put(0, name);
        for (at, v) in [(100, *mode as u64), (108, 0), (116, 0)] { put(at, &format!("{v:07o}")) }
        put(124, &format!("{:011o}", data.len()));
        put(136, &format!("{now:011o}"));
        put(148, "        ");
        put(156, if name.ends_with('/') { "5" } else { "0" });
        put(257, "ustar\u{0}00root");
        put(297, "root");
        let sum: u32 = h.iter().map(|b| *b as u32).sum();
        h[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
        out.extend(h);
        out.extend(*data);
        out.resize(out.len().next_multiple_of(512), 0);
    }
    out.resize(out.len() + 1024, 0);
    out
}

fn xz(d: &[u8]) -> Res<Vec<u8>> {
    let mut w = lzma_rust2::XzWriter::new(vec![], lzma_rust2::XzOptions::with_preset(9))?;
    w.write_all(d)?;
    Ok(w.finish()?)
}

fn gzip(d: &[u8]) -> Vec<u8> {
    [&[0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 2, 3][..], &miniz_oxide::deflate::compress_to_vec(d, 9), &bootstate::crc32(d).to_le_bytes(), &(d.len() as u32).to_le_bytes()].concat()
}

fn deb(control: &str, files: &[(&str, u32, &[u8])], now: u64) -> Res<Vec<u8>> {
    let mut out = b"!<arch>\n".to_vec();
    for (name, d) in [("debian-binary", b"2.0\n".to_vec()), ("control.tar.xz", xz(&tar(&[("./control", 0o644, control.as_bytes())], now))?), ("data.tar.xz", xz(&tar(files, now))?)] {
        out.extend(format!("{name:<16}{now:<12}{:<6}{:<6}{:<8}{:<10}`\n", 0, 0, 100644, d.len()).bytes());
        out.extend(&d);
        if d.len() % 2 == 1 { out.push(b'\n') }
    }
    Ok(out)
}

fn date(secs: u64) -> String {
    let (days, s) = ((secs / 86400) as i64, secs % 86400);
    let z = days + 719468;
    let (era, doe) = (z.div_euclid(146097), z.rem_euclid(146097));
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    format!("{}, {:02} {} {} {:02}:{:02}:{:02} UTC", ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"][days.rem_euclid(7) as usize], doy - (153 * mp + 2) / 5 + 1,
        MONTHS[m as usize - 1], yoe + era * 400 + (m <= 2) as i64, s / 3600, s / 60 % 60, s % 60)
}

/// Written beside the old file and moved over it: a visitor gets one or the other, never half.
fn replace(p: &Path, d: &[u8]) -> Res<()> {
    fs::create_dir_all(p.parent().ok_or("no parent directory")?)?;
    let tmp = p.with_extension("new~");
    fs::write(&tmp, d)?;
    Ok(fs::rename(tmp, p)?)
}

/// The signed file that vouches for the index, and until when computers accept it.
fn release(index: &[u8], gz: &[u8], private: &str, now: u64) -> Res<(String, String)> {
    let line = |d: &[u8], p: &str| format!(" {} {} {p}\n", hex(&Sha256::digest(d)), d.len());
    let until = date(now + VALID_DAYS * 86400);
    let text = format!("Origin: SigerOS\nLabel: SigerOS\nSuite: stable\nCodename: stable\nDate: {}\nValid-Until: {until}\nArchitectures: arm64\nComponents: main\nSHA256:\n{}{}", date(now),
        line(index, INDEX.trim_end_matches(".gz")), line(gz, INDEX));
    Ok((sign(&text, private, now as u32)?, until))
}

/// Signs the list again, with nothing new in it, so that computers go on accepting it.
fn renew(root: &Path, private: &str, now: u64) -> Res<String> {
    let suite = root.join(SYSTEM_SUITE);
    let read = |f: &str| fs::read(suite.join(f)).map_err(|e| format!("{}: {e}", suite.join(f).display()));
    // Only what was signed before: a list that somebody changed on this disk must not get a new signature.
    let (_, sum) = repo::index_of(&String::from_utf8(read("InRelease")?)?, &public(private)?)?;
    let (gz, index) = (read(INDEX)?, read(INDEX.trim_end_matches(".gz"))?);
    repo::check(&gz, &sum)?;
    if repo::unzip(&gz)?.as_bytes() != index { return Err("the two copies of the index differ".into()) }
    let (signed, until) = release(&index, &gz, private, now)?;
    replace(&suite.join("InRelease"), signed.as_bytes())?;
    Ok(until)
}

struct New<'a> { version: &'a str, kind: &'a str, notes: &'a str, build: u64, amros: &'a [u8] }

fn publish(root: &Path, private: &str, n: &New) -> Res<String> {
    let v = numbers(n.version);
    if v.len() != 3 || n.version != v.iter().map(u32::to_string).collect::<Vec<_>>().join(".") { return Err(format!("{}: a version has three numbers, like 0.2.1", n.version).into()) }
    if !KINDS.contains(&n.kind) { return Err(format!("unknown kind {}; choose from: {}", n.kind, KINDS.join(", ")).into()) }
    let suite = root.join(SYSTEM_SUITE);
    let list = suite.join(INDEX.trim_end_matches(".gz"));
    let old = fs::read_to_string(&list).unwrap_or_default();
    if let Ok(o) = repo::newest_system(&old) { if numbers(&o.package.release) >= v { return Err(format!("{} is already published; a new version needs a higher number", o.package.release).into()) } }

    let os = format!("NAME=SigerOS\nID=sigeros\nVERSION_ID={}\n", n.version);
    let stamp = format!("{}\n", n.build);
    let files: &[(&str, u32, &[u8])] = &[("./bin/", 0o755, b""), ("./bin/amros", 0o755, n.amros), ("./etc/", 0o755, b""), ("./etc/build-time", 0o644, stamp.as_bytes()), ("./etc/os-release", 0o644, os.as_bytes())];
    let notes: String = n.notes.lines().map(|l| if l.trim().is_empty() { " .\n".into() } else { format!(" {}\n", l.trim()) }).collect();
    let control = format!("Package: {SYSTEM}\nVersion: {}\nArchitecture: arm64\nMaintainer: SigerOS\nInstalled-Size: {}\nSigerOS-Kind: {}\nSigerOS-Build: {}\nDescription: SigerOS system and desktop\n{notes}",
        n.version, n.amros.len().div_ceil(1024), n.kind, n.build);
    let d = deb(&control, files, n.build)?;
    let path = format!("pool/main/s/{SYSTEM}/{SYSTEM}_{}_arm64.deb", n.version);
    let entry = format!("{}Filename: {path}\nSize: {}\nSHA256: {}\n", control, d.len(), hex(&Sha256::digest(&d)));
    let index = if old.is_empty() { entry } else { format!("{}\n\n{entry}", old.trim_end()) };
    let gz = gzip(index.as_bytes());
    let (signed, until) = release(index.as_bytes(), &gz, private, n.build)?;
    // The signed file goes last: until then everybody still sees the previous version, complete.
    replace(&root.join(&path), &d)?;
    replace(&list, index.as_bytes())?;
    replace(&suite.join(INDEX), &gz)?;
    replace(&suite.join("InRelease"), signed.as_bytes())?;
    Ok(format!("{path} ({:.2} MB)\nvalid until {until}", d.len() as f64 / 1048576.0))
}

fn main() -> Res<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let need = |k: &str| args.iter().position(|a| a == k).and_then(|i| args.get(i + 1)).cloned().ok_or(format!("missing {k}"));
    // Tests make old lists with --at.
    let now = || -> Res<u64> { if args.iter().any(|a| a == "--at") { Ok(need("--at")?.parse()?) } else { Ok(SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs()) } };
    match args.first().map(String::as_str) {
        Some("key") => fs::write(need("--out")?, public(&need("--private")?)?)?,
        Some("add") => {
            let (amros, notes) = (fs::read(need("--amros")?)?, fs::read_to_string(need("--notes")?)?);
            println!("{}", publish(Path::new(&need("--repo")?), &need("--private")?, &New { version: &need("--version")?, kind: &need("--kind")?, notes: &notes, build: now()?, amros: &amros })?);
        }
        Some("renew") => println!("valid until {}", renew(Path::new(&need("--repo")?), &need("--private")?, now()?)?),
        _ => return Err("usage: mkrepo key --private PEM --out FILE | mkrepo add --repo DIR --private PEM --amros FILE --version X.Y.Z --kind KIND --notes FILE [--at SECONDS] | mkrepo renew --repo DIR --private PEM [--at SECONDS]".into()),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Publish twice, and read the result with the code of the running system.
    #[test] fn published_and_read_back() {
        let d = std::env::temp_dir().join(format!("sigeros-repo-{}", std::process::id()));
        fs::create_dir_all(&d).unwrap();
        let pem = d.join("key.pem").to_string_lossy().into_owned();
        assert!(Command::new("openssl").args(["genrsa", "-out", &pem, "2048"]).stderr(Stdio::null()).status().unwrap().success());
        let key = public(&pem).unwrap();
        let big: Vec<u8> = (0..300_001u32).map(|i| (i.wrapping_mul(i) >> 7) as u8).collect();
        let new = |version, build| New { version, kind: "patch", notes: "First note.\n\nSecond note.", build, amros: &big };
        publish(&d, &pem, &new("0.2.9", 1_766_638_800)).unwrap();
        publish(&d, &pem, &new("0.2.10", 1_766_725_200)).unwrap();
        for v in ["0.2.10", "0.2.1", "1.0", "1.0.0-x", "01.0.0"] { assert!(publish(&d, &pem, &new(v, 1)).is_err(), "{v}") }

        let signed = fs::read_to_string(d.join(SYSTEM_SUITE).join("InRelease")).unwrap();
        assert!(signed.contains("Date: Fri, 26 Dec 2025 05:00:00 UTC"));
        let (size, sum) = repo::index_of(&signed, &key).unwrap();
        assert!(repo::index_of(&signed.replace("Suite: stable", "Suite: stablo"), &key).is_err() && repo::index_of(&signed, pgp::ARMBIAN).is_err());
        let gz = fs::read(d.join(SYSTEM_SUITE).join(INDEX)).unwrap();
        assert_eq!(gz.len() as u64, size);
        repo::check(&gz, &sum).unwrap();
        let r = repo::newest_system(&repo::unzip(&gz).unwrap()).unwrap();
        assert_eq!((r.package.release.as_str(), r.build, r.kind.as_str(), r.notes.len()), ("0.2.10", 1_766_725_200, "patch", 2));
        let f = fs::read(d.join(&r.package.path)).unwrap();
        assert_eq!(f.len() as u64, r.package.size);
        repo::check(&f, &r.package.sha256).unwrap();
        let mut got = vec![];
        kpkg::deb::files(&f[..], &mut |_| true, &mut |p, d| got.push((p.to_string(), d))).unwrap();
        assert_eq!(got.iter().map(|g| g.0.as_str()).collect::<Vec<_>>(), ["bin/amros", "etc/build-time", "etc/os-release"]);
        assert_eq!(got[0].1, big);

        // Valid for so many days and not a second longer, until it is signed again.
        let end = 1_766_725_200 + VALID_DAYS * 86400;
        assert_eq!(repo::seconds(&date(end)), Some(end));
        assert!(repo::in_time(&signed, &key, end).is_ok() && repo::in_time(&signed, &key, 0).is_ok());
        assert!(repo::in_time(&signed, &key, end + 1).unwrap_err().contains("only valid until Tue, 24 Feb 2026 05:00:00 UTC"));
        assert!(repo::in_time(&signed.replace("Valid-Until: Tue, 24 Feb 2026", "Valid-Until: Tue, 24 Feb 2036"), &key, end).is_err());
        renew(&d, &pem, end + 1).unwrap();
        let again = fs::read_to_string(d.join(SYSTEM_SUITE).join("InRelease")).unwrap();
        assert!(repo::in_time(&again, &key, end + 1).is_ok() && repo::index_of(&again, &key).unwrap() == (size, sum));
        // A list that is not what was signed gets no new signature.
        fs::write(d.join(SYSTEM_SUITE).join(INDEX), gzip(b"Package: other\n")).unwrap();
        assert!(renew(&d, &pem, end + 2).is_err());
        assert_eq!(fs::read_to_string(d.join(SYSTEM_SUITE).join("InRelease")).unwrap(), again);
        fs::remove_dir_all(d).unwrap();
    }
}
