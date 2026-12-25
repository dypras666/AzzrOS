// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! Talking to other computers: Windows file sharing, and seeing and steering a screen from afar.
pub mod keys;
pub mod ntlm;
pub mod rdp;
pub mod remote;
pub mod resolve;
pub mod rpc;
pub mod smb;
pub mod vnc;
pub mod vncd;

/// Text the way Windows writes it.
pub fn utf16(s: &str) -> Vec<u8> { s.encode_utf16().flat_map(u16::to_le_bytes).collect() }
pub fn from_utf16(b: &[u8]) -> String { String::from_utf16_lossy(&b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()) }

pub fn random<const N: usize>() -> [u8; N] {
    use std::io::Read;
    let mut b = [0; N];
    // Without good random numbers no password exchange is safe, so stop here instead.
    std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut b)).expect("/dev/urandom");
    b
}

/// "WORKGROUP\name" as the domain and the name.
pub fn split_user(s: &str) -> (&str, &str) { s.split_once('\\').unwrap_or(("", s)) }
