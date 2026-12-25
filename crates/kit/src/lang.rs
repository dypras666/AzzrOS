// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! The languages of the interface, and how each writes numbers, times and dates.
use std::cell::Cell;

pub const LANGS: [(&str, &str); 6] = [("id", "Bahasa Indonesia"), ("en", "English"), ("ms", "Bahasa Melayu"), ("es", "Español"), ("fr", "Français"), ("de", "Deutsch")];

thread_local!(static LANG: Cell<usize> = const { Cell::new(0) });
pub fn set_lang(i: usize) { LANG.set(i.min(LANGS.len() - 1)) }
pub fn lang() -> usize { LANG.get() }

pub fn decimal() -> char { if matches!(lang(), 1 | 2) { '.' } else { ',' } }
/// The mark between thousands.
pub fn thousands() -> char { if decimal() == ',' { '.' } else { ',' } }
pub fn time(h: u32, m: u32) -> String { format!("{h:02}{}{m:02}", if lang() == 0 { '.' } else { ':' }) }
pub fn day(i: usize) -> &'static str {
    [["Min", "Sen", "Sel", "Rab", "Kam", "Jum", "Sab"], ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"], ["Ahd", "Isn", "Sel", "Rab", "Kha", "Jum", "Sab"],
     ["dom", "lun", "mar", "mié", "jue", "vie", "sáb"], ["dim.", "lun.", "mar.", "mer.", "jeu.", "ven.", "sam."], ["So", "Mo", "Di", "Mi", "Do", "Fr", "Sa"]][lang()][i % 7]
}
pub fn month(i: usize) -> &'static str {
    [["Jan", "Feb", "Mar", "Apr", "Mei", "Jun", "Jul", "Agu", "Sep", "Okt", "Nov", "Des"], ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"],
     ["Jan", "Feb", "Mac", "Apr", "Mei", "Jun", "Jul", "Ogos", "Sep", "Okt", "Nov", "Dis"], ["ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sep", "oct", "nov", "dic"],
     ["janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.", "déc."], ["Jan", "Feb", "März", "Apr", "Mai", "Juni", "Juli", "Aug", "Sept", "Okt", "Nov", "Dez"]][lang()][i % 12]
}

/// Look a text up in a table whose rows hold it in every language, Indonesian first, which is also the key.
/// Anything without a translation stays as it is.
pub fn find(table: &'static [[&'static str; 6]], s: &'static str) -> &'static str {
    match lang() { 0 => s, l => table.iter().find(|r| r[0] == s).map_or(s, |r| r[l]) }
}
