// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! Lists the shared folders of a computer: shares HOST [USER]. The password is read from standard input.
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let mut p = String::new();
    let _ = std::io::stdin().read_line(&mut p);
    match net::smb::shares(&a[0], a.get(1).map_or("", |s| s), p.trim_end_matches('\n')) {
        Ok(l) => for s in l { println!("{}\t{}", s.name, s.note) },
        Err(e) => { eprintln!("{e}"); std::process::exit(1) }
    }
}
