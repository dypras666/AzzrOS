// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! Debian version numbers, and the relations between packages that use them.
use std::cmp::Ordering;

/// Letters sort before other characters, and `~` before even the end.
fn weight(c: Option<&u8>) -> i32 { match c { None => 0, Some(b'~') => -1, Some(c) if c.is_ascii_digit() => 0, Some(c) if c.is_ascii_alphabetic() => *c as i32, Some(c) => *c as i32 + 256 } }

fn part(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a.as_bytes(), b.as_bytes());
    let digit = |s: &[u8]| s.first().is_some_and(|c| c.is_ascii_digit());
    while !a.is_empty() || !b.is_empty() {
        while (!a.is_empty() && !digit(a)) || (!b.is_empty() && !digit(b)) {
            match weight(a.first()).cmp(&weight(b.first())) { Ordering::Equal => {} o => return o }
            (a, b) = (a.get(1..).unwrap_or(&[]), b.get(1..).unwrap_or(&[]));
        }
        let number = |s: &mut &[u8]| { let n = s.iter().take_while(|c| c.is_ascii_digit()).count(); let (d, r) = s.split_at(n); *s = r; let z = d.iter().take_while(|c| **c == b'0').count(); d[z..].to_vec() };
        let (x, y) = (number(&mut a), number(&mut b));
        match x.len().cmp(&y.len()).then_with(|| x.cmp(&y)) { Ordering::Equal => {} o => return o }
    }
    Ordering::Equal
}

pub fn compare(a: &str, b: &str) -> Ordering {
    let split = |v: &str| { let (e, r) = v.split_once(':').map_or((0, v), |(e, r)| (e.parse::<u64>().unwrap_or(0), r)); let (u, d) = r.rsplit_once('-').unwrap_or((r, "")); (e, u.to_string(), d.to_string()) };
    let ((ea, ua, da), (eb, ub, db)) = (split(a.trim()), split(b.trim()));
    ea.cmp(&eb).then_with(|| part(&ua, &ub)).then_with(|| part(&da, &db))
}

/// Whether one alternative such as `name (>= 1.2)` or `name:any` is satisfied by a package.
fn meets(want: &str, name: &str, version: &str) -> bool {
    let (n, rel) = want.split_once('(').map_or((want, None), |(n, r)| (n, r.split(')').next()));
    if n.split([':', '[', '<']).next().map(str::trim) != Some(name) { return false }
    let Some(rel) = rel.map(str::trim) else { return true };
    let (op, v) = rel.split_at(rel.find(|c: char| !"<>=".contains(c)).unwrap_or(rel.len()));
    let o = compare(version, v);
    match op { ">=" | ">" => o.is_ge(), "<=" | "<" => o.is_le(), "=" => o.is_eq(), ">>" => o.is_gt(), "<<" => o.is_lt(), _ => false }
}

/// The first requirement in a `Depends` field that none of the packages fulfils.
pub fn unmet<'a>(field: &'a str, have: &[(String, String)]) -> Option<&'a str> {
    field.split(',').map(str::trim).filter(|d| !d.is_empty()).find(|d| !d.split('|').any(|alt| have.iter().any(|(n, v)| meets(alt, n, v))))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn versions() {
        for (a, b) in [("1.0", "1.1"), ("1.9", "1.10"), ("1.0~rc1", "1.0"), ("1.0", "1.0-1"), ("1.0-1", "1.0-2"), ("9", "1:0"), ("1.0a", "1.0b"), ("1.0a", "1.0+"), ("1.0~~", "1.0~"), ("1.0", "1.0a"), ("0.1.0", "0.2")] {
            assert_eq!(compare(a, b), Ordering::Less, "{a} {b}");
            assert_eq!(compare(b, a), Ordering::Greater, "{b} {a}");
        }
        for (a, b) in [("1.0", "1.0"), ("1.00", "1.0"), ("0:1", "1")] { assert_eq!(compare(a, b), Ordering::Equal) }
    }
    #[test] fn relations() {
        let have = [("sigeros".to_string(), "0.1.0".to_string()), ("lembar".into(), "2.0".into())];
        for ok in ["", "sigeros", "sigeros (>= 0.1.0), lembar", "libc6 (>= 2.3) | sigeros (<< 1)", "lembar:any (= 2.0)", " sigeros(>=0.1) "] { assert_eq!(unmet(ok, &have), None, "{ok}") }
        for (no, what) in [("libc6 (>= 2.3)", "libc6 (>= 2.3)"), ("sigeros, lembar (>> 2.0)", "lembar (>> 2.0)"), ("sigeros (>= 0.2) | x", "sigeros (>= 0.2) | x")] { assert_eq!(unmet(no, &have), Some(what)) }
    }
}
