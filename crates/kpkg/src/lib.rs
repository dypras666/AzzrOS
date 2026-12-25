// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! Packages for updates, from Armbian (kernels) and from our own server (the system): proving they are genuine,
//! unpacking them, and picking drivers. Used by the image builder and by the running system, so that both choose alike.
pub mod deb;
pub mod drivers;
pub mod pgp;
pub mod repo;

pub use sha2;

pub fn hex(d: &[u8]) -> String { d.iter().map(|b| format!("{b:02x}")).collect() }
