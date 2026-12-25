// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

/// Shell-style matching: `*`, `?`, `[a-z]`, `[!a-z]`.
pub fn matches(pat: &[u8], s: &[u8]) -> bool {
    let (mut p, mut i, mut star) = (0, 0, None);
    while i < s.len() {
        let step = match pat.get(p) {
            Some(b'*') => { star = Some((p, i)); p += 1; continue }
            Some(b'?') => Some(p + 1),
            Some(b'[') => class(pat, p, s[i]),
            Some(c) => (*c == s[i]).then_some(p + 1),
            None => None,
        };
        match (step, star) {
            (Some(n), _) => { p = n; i += 1 }
            // Let the last star swallow one more character and try again.
            (None, Some((sp, si))) => { p = sp + 1; i = si + 1; star = Some((sp, si + 1)) }
            _ => return false,
        }
    }
    pat[p..].iter().all(|c| *c == b'*')
}

/// If `c` is in the class starting at `p`, the index after the class.
fn class(pat: &[u8], p: usize, c: u8) -> Option<usize> {
    let neg = matches!(pat.get(p + 1), Some(b'!' | b'^'));
    let start = p + 1 + neg as usize;
    let end = start + 1 + pat.get(start + 1..)?.iter().position(|b| *b == b']')?;
    let (set, mut i, mut hit) = (&pat[start..end], 0, false);
    while i < set.len() {
        if i + 2 < set.len() && set[i + 1] == b'-' { hit |= set[i] <= c && c <= set[i + 2]; i += 3 } else { hit |= set[i] == c; i += 1 }
    }
    (hit != neg).then_some(end + 1)
}

#[cfg(test)]
mod tests {
    use super::matches;
    #[test] fn globs() {
        let m = |a: &str, b: &str| matches(a.as_bytes(), b.as_bytes());
        assert!(m("*.txt", "a.txt") && m("a*b*c", "aXbYbZc") && m("[a-c]?", "bz") && m("[!a]x", "bx") && m("**", ""));
        assert!(!m("*.txt", "a.txtx") && !m("[a-c]", "d") && !m("a", "") && !m("[a", "a"));
        assert!(m("usb:v*p*d*dc*dsc*dp*ic03isc*ip*in*", "usb:v0627p0001d0000dc00dsc00dp00ic03isc01ip01in00"));
        assert!(m("virtio:d00000010v*", "virtio:d00000010v00001AF4"));
    }
}
