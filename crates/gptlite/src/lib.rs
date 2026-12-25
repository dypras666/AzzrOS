// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! Just enough GPT to make an image and to grow its last partition later.
pub const SECTOR: u64 = 512;
pub const ENTRIES: u64 = 32; // sectors taken by the 128 partition entries
pub const DATA_NAME: &str = "amr-data";
/// EFI System Partition, and "basic data", in on-disk byte order.
pub const ESP: [u8; 16] = [0x28, 0x73, 0x2a, 0xc1, 0x1f, 0xf8, 0xd2, 0x11, 0xba, 0x4b, 0x00, 0xa0, 0xc9, 0x3e, 0xc9, 0x3b];
pub const BASIC: [u8; 16] = [0xa2, 0xa0, 0xd0, 0xeb, 0xe5, 0xb9, 0x33, 0x44, 0x87, 0xc0, 0x68, 0xb6, 0xb7, 0x26, 0x99, 0xc7];

#[derive(Clone, Debug, PartialEq)]
pub struct Part { pub kind: [u8; 16], pub guid: [u8; 16], pub first: u64, pub last: u64, pub attrs: u64, pub name: String }

pub fn crc32(data: &[u8]) -> u32 {
    let mut c = !0u32;
    for b in data { c ^= *b as u32; for _ in 0..8 { c = c >> 1 ^ (0xedb8_8320 & (c & 1).wrapping_neg()) } }
    !c
}

/// The last sector partitions may use on a disk of this size.
pub fn last_usable(sectors: u64) -> u64 { sectors - ENTRIES - 2 }

/// Returns what goes at sector 0 and what goes at `sectors - 33`.
pub fn build(sectors: u64, disk: [u8; 16], parts: &[Part]) -> (Vec<u8>, Vec<u8>) {
    let mut table = vec![0u8; (ENTRIES * SECTOR) as usize];
    for (p, e) in parts.iter().zip(table.chunks_mut(128)) {
        e[..16].copy_from_slice(&p.kind);
        e[16..32].copy_from_slice(&p.guid);
        e[32..40].copy_from_slice(&p.first.to_le_bytes());
        e[40..48].copy_from_slice(&p.last.to_le_bytes());
        e[48..56].copy_from_slice(&p.attrs.to_le_bytes());
        for (u, d) in p.name.encode_utf16().take(35).zip(e[56..].chunks_mut(2)) { d.copy_from_slice(&u.to_le_bytes()) }
    }
    let header = |own: u64, other: u64, entries: u64| {
        let mut h = vec![0u8; SECTOR as usize];
        h[..8].copy_from_slice(b"EFI PART");
        h[8..12].copy_from_slice(&0x10000u32.to_le_bytes());
        h[12..16].copy_from_slice(&92u32.to_le_bytes());
        for (o, v) in [(24, own), (32, other), (40, ENTRIES + 2), (48, last_usable(sectors)), (72, entries)] { h[o..o + 8].copy_from_slice(&v.to_le_bytes()) }
        h[56..72].copy_from_slice(&disk);
        for (o, v) in [(80, 128), (84, 128), (88, crc32(&table))] { h[o..o + 4].copy_from_slice(&v.to_le_bytes()) }
        let c = crc32(&h[..92]);
        h[16..20].copy_from_slice(&c.to_le_bytes());
        h
    };
    let mut head = vec![0u8; SECTOR as usize];
    let n = (sectors - 1).min(u32::MAX as u64) as u32;
    head[446..462].copy_from_slice(&[0, 0, 2, 0, 0xee, 0xff, 0xff, 0xff, 1, 0, 0, 0, n as u8, (n >> 8) as u8, (n >> 16) as u8, (n >> 24) as u8]);
    head[510..512].copy_from_slice(&[0x55, 0xaa]);
    head.extend(header(1, sectors - 1, 2));
    head.extend(&table);
    let mut tail = table.clone();
    tail.extend(header(sectors - 1, 1, sectors - 1 - ENTRIES));
    (head, tail)
}

/// Read the first 34 sectors of a disk. `None` if it is not a table `build` could have made, or is damaged.
pub fn parse(head: &[u8]) -> Option<([u8; 16], Vec<Part>)> {
    let h = head.get(512..1024)?;
    let table = head.get(1024..1024 + (ENTRIES * SECTOR) as usize)?;
    let u32_at = |b: &[u8], o: usize| u32::from_le_bytes(b[o..o + 4].try_into().unwrap());
    let u64_at = |b: &[u8], o: usize| u64::from_le_bytes(b[o..o + 8].try_into().unwrap());
    let mut z = h[..92].to_vec();
    z[16..20].fill(0);
    let known = &h[..8] == b"EFI PART" && u32_at(h, 12) == 92 && u64_at(h, 72) == 2 && u32_at(h, 80) == 128 && u32_at(h, 84) == 128;
    if !known || crc32(&z) != u32_at(h, 16) || crc32(table) != u32_at(h, 88) { return None }
    let parts = table.chunks(128).take_while(|e| e[..16] != [0; 16]).map(|e| {
        let name: Vec<u16> = e[56..].chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|u| *u != 0).collect();
        Part { kind: e[..16].try_into().unwrap(), guid: e[16..32].try_into().unwrap(), first: u64_at(e, 32), last: u64_at(e, 40), attrs: u64_at(e, 48), name: String::from_utf16_lossy(&name) }
    }).collect();
    Some((h[56..72].try_into().ok()?, parts))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn round_trip() {
        assert_eq!(crc32(b"123456789"), 0xcbf43926);
        let parts = vec![Part { kind: ESP, guid: [1; 16], first: 2048, last: 9999, attrs: 0, name: "boot".into() }, Part { kind: BASIC, guid: [2; 16], first: 10240, last: 20000, attrs: 0, name: DATA_NAME.into() }];
        let (mut head, tail) = build(40000, [7; 16], &parts);
        assert_eq!((head.len(), tail.len()), (34 * 512, 33 * 512));
        assert_eq!(parse(&head), Some(([7; 16], parts)));
        head[1024 + 40] ^= 1;
        assert_eq!(parse(&head), None);
    }
}
