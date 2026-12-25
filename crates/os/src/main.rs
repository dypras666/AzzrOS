// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! One static program that is the whole of userland: started as PID 1 it is init, and otherwise
//! the name it was called by picks a tool.
#[cfg(target_os = "linux")] mod disk;
#[cfg(target_os = "linux")] mod homes;
#[cfg(target_os = "linux")] mod init;
#[cfg(target_os = "linux")] mod modules;
#[cfg(target_os = "linux")] mod net;
#[cfg(target_os = "linux")] mod session;
#[cfg(target_os = "linux")] mod smb;
#[cfg(target_os = "linux")] mod smbd;
#[cfg(target_os = "linux")] mod vncd;
#[cfg_attr(not(target_os = "linux"), allow(dead_code))] mod dhcp;
mod dpkg;
mod fetch;
mod glob;
mod http;
#[cfg_attr(not(target_os = "linux"), allow(dead_code))] mod images;
mod kernel;
mod record;
mod sh;
#[cfg_attr(not(target_os = "linux"), allow(dead_code))] mod store;
mod tools;
mod update;

fn main() {
    let args: Vec<String> = std::env::args_os().map(|a| a.to_string_lossy().into_owned()).collect();
    #[cfg(target_os = "linux")]
    if std::process::id() == 1 { init::run() }
    let base = args.first().map_or("", |a| a.rsplit('/').next().unwrap_or("")).trim_start_matches('-').to_string();
    // "amros ls -l" works as well as "ls -l".
    let (name, rest) = if base == "amros" { (args.get(1).cloned().unwrap_or_else(|| "help".into()), args.get(2..).unwrap_or(&[])) } else { (base, &args[1..]) };
    #[cfg(target_os = "linux")] session::confine(&name);
    std::process::exit(tools::run(&name, rest));
}
