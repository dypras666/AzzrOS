// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! A new version that passes its self-test and then makes the kernel panic: as PID 1 it simply ends.
fn main() {
    if std::process::id() == 1 { eprintln!("broken init: ending now"); std::process::exit(1) }
    println!("{}", env!("SIGEROS_VERSION"));
}
