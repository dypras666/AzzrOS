// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! Keys as each protocol names them: evdev codes here, X11 key symbols in VNC, scan codes in RDP.
use desktop::keys::{PLAIN, SHIFT};

pub const LEFT_SHIFT: u16 = 42;
pub const CAPS_LOCK: u16 = 58;
pub const NUM_LOCK: u16 = 69;
/// Keys that type nothing: evdev code and X11 symbol.
const NAMED: &[(u16, u32)] = &[
    (1, 0xff1b), (14, 0xff08), (15, 0xff09), (28, 0xff0d), (29, 0xffe3), (42, 0xffe1), (54, 0xffe2), (56, 0xffe9), (58, 0xffe5), (69, 0xff7f), (70, 0xff14), (96, 0xff8d), (97, 0xffe4), (100, 0xffea),
    (59, 0xffbe), (60, 0xffbf), (61, 0xffc0), (62, 0xffc1), (63, 0xffc2), (64, 0xffc3), (65, 0xffc4), (66, 0xffc5), (67, 0xffc6), (68, 0xffc7), (87, 0xffc8), (88, 0xffc9),
    (102, 0xff50), (105, 0xff51), (103, 0xff52), (106, 0xff53), (108, 0xff54), (104, 0xff55), (109, 0xff56), (107, 0xff57), (110, 0xff63), (111, 0xffff), (99, 0xff61), (119, 0xff13), (125, 0xffeb), (126, 0xffec), (127, 0xff67),
    (55, 0xffaa), (74, 0xffad), (78, 0xffab), (83, 0xffae), (98, 0xffaf), (71, 0xffb7), (72, 0xffb8), (73, 0xffb9), (75, 0xffb4), (76, 0xffb5), (77, 0xffb6), (79, 0xffb1), (80, 0xffb2), (81, 0xffb3), (82, 0xffb0),
];
/// Other symbols that mean one of the keys above.
const ALSO: &[(u32, u16)] = &[(0xffe7, 125), (0xffe8, 126), (0xfe03, 100), (0xff7e, 100), (0xff20, 100), (0xfe20, 15), (0xff95, 102), (0xff96, 105), (0xff97, 103), (0xff98, 106), (0xff99, 108), (0xff9a, 104), (0xff9b, 109), (0xff9c, 107), (0xff9e, 110), (0xff9f, 111)];

pub fn symbol(code: u16, shift: bool, caps: bool) -> Option<u32> {
    if let Some(n) = NAMED.iter().find(|n| n.0 == code) { return Some(n.1) }
    let plain = *PLAIN.get(code as usize)?;
    (plain != 0).then(|| if shift != (caps && plain.is_ascii_lowercase()) { SHIFT[code as usize] } else { plain } as u32)
}
/// The key for a symbol, and whether Shift has to be held; nothing if it does not matter.
pub fn code(symbol: u32) -> Option<(u16, Option<bool>)> {
    if let Some(n) = NAMED.iter().find(|n| n.1 == symbol) { return Some((n.0, None)) }
    if let Some(n) = ALSO.iter().find(|n| n.0 == symbol) { return Some((n.1, None)) }
    let c = u8::try_from(symbol).ok().filter(|c| (32..127).contains(c))?;
    let find = |t: &[u8; 58]| (0..58u16).filter(|i| *i != 55).find(|i| t[*i as usize] == c);
    find(PLAIN).map(|i| (i, Some(false))).or_else(|| find(SHIFT).map(|i| (i, Some(true)))).map(|(i, s)| (i, if c == b' ' { None } else { s }))
}
/// The scan code, and whether it is one of the extended ones.
pub fn scan(code: u16) -> Option<(bool, u8)> {
    Some(match code {
        1..=83 | 86..=88 => (false, code as u8),
        96 => (true, 0x1c), 97 => (true, 0x1d), 98 => (true, 0x35), 99 => (true, 0x37), 100 => (true, 0x38),
        102..=104 => (true, (code - 102) as u8 + 0x47), 105 => (true, 0x4b), 106 => (true, 0x4d), 107..=111 => (true, (code - 107) as u8 + 0x4f),
        113 => (true, 0x20), 114 => (true, 0x2e), 115 => (true, 0x30), 125..=127 => (true, (code - 125) as u8 + 0x5b),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keys_go_there_and_back() {
        for c in 1..128u16 {
            for shift in [false, true] {
                let Some(s) = symbol(c, shift, false) else { continue };
                let (back, needs) = code(s).unwrap();
                assert_eq!(back, c);
                assert!(needs.is_none_or(|n| n == shift), "{c} {s:#x}");
            }
        }
        assert_eq!(symbol(30, false, true), Some('A' as u32));
        assert_eq!(symbol(2, false, true), Some('1' as u32));
        assert_eq!((scan(103), scan(111), scan(108), scan(107)), (Some((true, 0x48)), Some((true, 0x53)), Some((true, 0x50)), Some((true, 0x4f))));
    }
}
