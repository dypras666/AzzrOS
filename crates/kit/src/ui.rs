// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! What windows and their contents have in common: input, menus, colours, and a few helpers.
use crate::gfx::*;
use std::cell::Cell;
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Key { Char(char), Enter, Backspace, Tab, Esc, Left, Right, Up, Down, Home, End, PgUp, PgDn, Delete, F(u8) }

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Mods { pub shift: bool, pub ctrl: bool, pub cmd: bool }

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    Down { x: i32, y: i32, clicks: u32, right: bool, mods: Mods },
    Up { x: i32, y: i32 },
    /// Pointer moved; `held` while the button that went down in this window is still down.
    Move { x: i32, y: i32, held: bool },
    Leave,
    Wheel { x: i32, y: i32, dy: i32 },
    Key { key: Key, mods: Mods },
    /// A key that this window was told of has been let go. Modifiers may have changed since.
    KeyUp { key: Key, mods: Mods },
}

#[derive(Clone, Debug, PartialEq)]
pub struct MenuItem { pub label: String, pub key: Option<char>, pub cmd: u32 }
pub fn item(label: &str, key: Option<char>, cmd: u32) -> MenuItem { MenuItem { label: label.into(), key, cmd } }
pub fn separator() -> MenuItem { item("-", None, 0) }

pub const ACCENTS: [Color; 6] = [0xff2f6fed, 0xff8b54d9, 0xffd9487d, 0xffe0692f, 0xff2f9e5b, 0xff6b7280];

pub fn home() -> PathBuf { std::env::var_os("HOME").map_or_else(|| PathBuf::from("/"), PathBuf::from) }

/// Write to a sibling file and rename, so that pulling the plug never leaves half a file.
pub fn write_atomic(path: &std::path::Path, data: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(d) = path.parent() { std::fs::create_dir_all(d)? }
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".tmp~");
    let tmp = path.with_file_name(name);
    let mut f = std::fs::File::create(&tmp)?;
    f.write_all(data)?;
    f.sync_all()?;
    std::fs::rename(&tmp, path)
}

#[derive(Clone, Copy)]
pub struct Theme {
    pub dark: bool, pub accent: Color, pub bg: Color, pub panel: Color, pub bar: Color, pub text: Color, pub dim: Color,
    pub line: Color, pub hover: Color, pub field: Color, pub glass: Color,
}

impl Theme {
    pub fn new(dark: bool, accent: Color) -> Self {
        if dark {
            Theme { dark: true, accent, bg: 0xff1e1f22, panel: 0xff27282c, bar: 0xff2e2f34, text: 0xffececee, dim: 0xffa0a2a8,
                    line: 0xff3b3d43, hover: 0x18ffffff, field: 0xff37393f, glass: 0xb026272b }
        } else {
            Theme { dark: false, accent, bg: 0xffffffff, panel: 0xfff3f3f5, bar: 0xffebebee, text: 0xff1c1d20, dim: 0xff686a71,
                    line: 0xffd9d9de, hover: 0x10000000, field: 0xffffffff, glass: 0xa8f6f6f8 }
        }
    }
}

thread_local!(static THEME: Cell<Theme> = Cell::new(Theme::new(false, ACCENTS[0])));
pub fn theme() -> Theme { THEME.get() }
pub fn set_theme(t: Theme) { THEME.set(t) }

/// A push button. `primary` fills it with the accent colour.
pub fn button(c: &mut Canvas, r: Rect, label: &str, primary: bool) {
    let t = theme();
    debug_assert!(text_width(Face::Ui, 13.0, label) <= r.w - 8, "{label:?} does not fit its button");
    if primary { c.rrect(r, 6, t.accent) } else { c.rrect(r, 6, t.field); c.rrect_outline(r, 6, 1.0, t.line) }
    c.text_center(r, Face::Ui, 13.0, if primary { 0xffffffff } else { t.text }, label);
}

pub fn human(n: u64) -> String {
    let (mut v, mut u) = (n as f64, 0);
    while v >= 1024.0 && u < 4 { v /= 1024.0; u += 1 }
    if u == 0 { format!("{n} B") } else { format!("{v:.1} {}", ["", "KB", "MB", "GB", "TB"][u]) }
}

/// (year, month, day, hour, minute, weekday with 0 = Sunday)
pub fn civil(secs: i64) -> (i64, u32, u32, u32, u32, u32) {
    let days = secs.div_euclid(86400);
    let s = secs.rem_euclid(86400);
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + (m <= 2) as i64, m as u32, (doy - (153 * mp + 2) / 5 + 1) as u32, (s / 3600) as u32, (s / 60 % 60) as u32, (days + 4).rem_euclid(7) as u32)
}

thread_local!(static OFFSET: Cell<i32> = const { Cell::new(0) });
/// Hours that local time is ahead of UTC, as the desktop said.
pub fn utc_offset() -> i32 { OFFSET.get() }
pub fn set_utc_offset(h: i32) { OFFSET.set(h) }

pub fn now_secs() -> i64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64) }
