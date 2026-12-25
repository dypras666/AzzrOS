//! Kernel packages from Armbian: proving they are genuine, unpacking them, and picking drivers.
//! Used by the image builder and by the running system, so that both choose alike.
pub mod deb;
pub mod drivers;
pub mod pgp;
pub mod repo;

pub use sha2;

/// The state file the boot program and the system share: "good 7.3.10-edge-arm64 …" padded to this size,
/// so that it can be rewritten in place without the file system having to move anything.
pub const STATE_LEN: usize = 128;

pub fn crc32(d: &[u8]) -> u32 {
    let mut t = [0u32; 256];
    for (i, e) in t.iter_mut().enumerate() { *e = (0..8).fold(i as u32, |c, _| if c & 1 == 1 { c >> 1 ^ 0xedb88320 } else { c >> 1 }) }
    !d.iter().fold(!0, |c, b| c >> 8 ^ t[(c as u8 ^ b) as usize])
}

pub fn hex(d: &[u8]) -> String { d.iter().map(|b| format!("{b:02x}")).collect() }

#[cfg(test)]
mod tests { #[test] fn crc() { assert_eq!(super::crc32(b"123456789"), 0xcbf43926) } }
