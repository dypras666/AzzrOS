// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! The RDP library's smart card support asks the linker for libdl. With musl all of that is in libc, and Rust's
//! copy of musl lacks the empty library that musl itself installs for this case.
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_ENV").is_ok_and(|e| e == "musl") {
        let dir = std::env::var("OUT_DIR").expect("cargo sets it");
        std::fs::write(format!("{dir}/libdl.a"), "!<arch>\n").expect("OUT_DIR can be written");
        println!("cargo:rustc-link-search=native={dir}");
    }
}
