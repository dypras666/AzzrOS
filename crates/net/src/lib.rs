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

/// Who has a connection to this port now, from the contents of /proc/net/tcp or /proc/net/tcp6.
pub fn connected(table: &str, port: u16) -> Vec<std::net::IpAddr> {
    let mut all: Vec<_> = table.lines().filter_map(|l| {
        let mut w = l.split_whitespace().skip(1);
        let (here, there, state) = (w.next()?, w.next()?, w.next()?);
        // Open, or closed only by the other side so far.
        if !matches!(state, "01" | "08") || u16::from_str_radix(here.rsplit(':').next()?, 16) != Ok(port) { return None }
        let a = there.split(':').next()?;
        // Words of 32 bits, each the way the processor keeps it.
        let b: Vec<u8> = (0..a.len() / 8).filter_map(|i| u32::from_str_radix(a.get(i * 8..i * 8 + 8)?, 16).ok()).flat_map(u32::to_ne_bytes).collect();
        Some(match <[u8; 16]>::try_from(&b[..]) { Ok(b) => std::net::IpAddr::from(b).to_canonical(), Err(_) => <[u8; 4]>::try_from(&b[..]).ok()?.into() })
    }).collect();
    all.sort_unstable();
    all.dedup();
    all
}

/// "WORKGROUP\name" as the domain and the name.
pub fn split_user(s: &str) -> (&str, &str) { s.split_once('\\').unwrap_or(("", s)) }

#[cfg(test)]
mod tests {
    #[cfg(target_endian = "little")]
    #[test] fn addresses_from_the_list_of_connections() {
        let head = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n";
        let six = format!("{head}   0: 00000000000000000000000000000000:01BD 00000000000000000000000000000000:0000 0A 00000000:00000000\n   1: 0000000000000000FFFF00000F02000A:01BD 0000000000000000FFFF00000202000A:C3F2 01 00000000:00000000\n   2: 0000000000000000FFFF00000F02000A:01BD 0000000000000000FFFF00000202000A:C3F4 08 00000000:00000000\n   3: B80D0120000000000000000001000000:01BD B80D0120000000000000000002000000:C3F2 01 00000000:00000000\n   4: 0000000000000000FFFF00000F02000A:01BD 0000000000000000FFFF00000302000A:C3F4 06 00000000:00000000\n   5: 0000000000000000FFFF00000F02000A:170C 0000000000000000FFFF00000402000A:C3F4 01 00000000:00000000\n");
        assert_eq!(super::connected(&six, 445).iter().map(|a| a.to_string()).collect::<Vec<_>>(), ["10.0.2.2", "2001:db8::2"]);
        assert_eq!(super::connected(&format!("{head}   0: 0F02000A:01BD 0202000A:C3F2 01 0:0\n"), 445), ["10.0.2.2".parse::<std::net::IpAddr>().unwrap()]);
        assert!(super::connected("", 445).is_empty() && super::connected("x\n 1: 2 3 01\n 1: :01BD é:1 01", 445).is_empty());
    }
}
