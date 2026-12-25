// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! mkdeb CONTROL OUT.deb PATH=SOURCE[:MODE]... PATH-\>TARGET...
//! For example: mkdeb control lembar_0.1.0_arm64.deb usr/bin/lembar=target/lembar:755 usr/share/doc/lembar/copyright=LICENSE
use mkdeb::{Item, What};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [control, out, items @ ..] = &args[..] else { eprintln!("usage: mkdeb CONTROL OUT.deb PATH=SOURCE[:MODE]... 'PATH->TARGET'..."); std::process::exit(2) };
    let read = |p: &str| std::fs::read(p).unwrap_or_else(|e| { eprintln!("mkdeb: {p}: {e}"); std::process::exit(1) });
    let items = items.iter().map(|i| {
        if let Some((path, to)) = i.split_once("->") { return Item { path: path.into(), mode: 0o777, what: What::Link(to.into()) } }
        let (path, from) = i.split_once('=').unwrap_or_else(|| { eprintln!("mkdeb: {i}: expected PATH=SOURCE"); std::process::exit(2) });
        let (from, mode) = match from.rsplit_once(':') { Some((f, m)) if u32::from_str_radix(m, 8).is_ok() => (f, u32::from_str_radix(m, 8).unwrap()), _ => (from, 0o644) };
        Item { path: path.into(), mode, what: What::File(read(from)) }
    }).collect();
    let time = std::env::var("SOURCE_DATE_EPOCH").ok().and_then(|s| s.parse().ok()).unwrap_or_else(|| std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()));
    let deb = mkdeb::build(&String::from_utf8_lossy(&read(control)), items, time);
    if let Err(e) = std::fs::write(out, &deb) { eprintln!("mkdeb: {out}: {e}"); std::process::exit(1) }
    println!("{out}  {:.2} MB", deb.len() as f64 / 1048576.0);
}
