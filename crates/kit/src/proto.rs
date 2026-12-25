// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! What the desktop and a program with a window say to each other.
//!
//! # Starting
//!
//! The desktop starts the program with two open file descriptors and names them in the environment
//! variable [`ENV`], as in `AZZROS_WINDOW=7,8`:
//!
//! 1. a stream socket (`AF_UNIX`, `SOCK_STREAM`) that carries messages both ways;
//! 2. a file without a name that holds the picture. The desktop makes it large enough before it
//!    announces a size with [`ToProgram::Resize`]; the program maps or writes it, but never changes its length.
//!
//! One process has one window. The first messages are always `Hello` and `Resize`. When either side
//! closes the socket the window is gone, and the program has to end.
//!
//! # Messages
//!
//! Every message is a 32-bit length, one byte that says what it is, and that many bytes of contents.
//! Numbers are little-endian; `i32` and `u32` take four bytes, a `bool` one. Text is a 32-bit length
//! in bytes followed by UTF-8. A reader skips messages it does not know, and ignores bytes at the end
//! of ones it does: that is how later versions add things.
//!
//! # Pictures
//!
//! Pixels are 32-bit words `0xAARRGGBB` in the machine's (little-endian) order, rows from top to bottom
//! without gaps, always opaque: a window of w by h uses w * h * 4 bytes from the start of the file.
//!
//! The program draws, then sends [`FromProgram::Frame`] with the size it drew for and the part that changed,
//! and leaves the file alone until [`ToProgram::Shown`] says that the picture is on the screen. Drawing the
//! next one only then keeps a game in step with the screen, and lets a minimised one rest, as nothing
//! is shown while a window is hidden. A frame for a size that is out of date gets no `Shown`; the `Resize`
//! that made it so is already on its way, and allows drawing again.
use crate::ui::{Event, Key, MenuItem, Mods};

pub const ENV: &str = "AZZROS_WINDOW";
/// 2 added the message for a key that is let go.
pub const VERSION: u32 = 2;
/// Nothing either side sends is longer than this.
pub const MAX: usize = 32 << 20;

#[derive(Clone, Debug, PartialEq)]
pub enum ToProgram {
    /// 1: `u32` version of this protocol.
    Hello { version: u32 },
    /// 2: `i32` width and height of the contents, the title bar not counted.
    Resize { w: i32, h: i32 },
    /// 3: `bool` dark, `u32` accent colour 0xAARRGGBB, `i32` hours from UTC, text language ("id", "en", ...).
    Look { dark: bool, accent: u32, utc_offset: i32, lang: String },
    /// 4 to 9, positions being `i32` pixels from the top left of the contents:
    /// 4 button down: x, y, `u32` clicks, `bool` right button, `u8` modifiers (1 shift, 2 ctrl, 4 cmd);
    /// 5 button up: x, y; 6 pointer moved: x, y, `bool` a button is held; 7 pointer left: nothing;
    /// 8 wheel: x, y, `i32` notches (up is positive); 9 key: `u32` key (a character, or one of [`key_code`]), `u8` modifiers.
    /// A key that repeats is sent again and again. Letters come as the keyboard types them, shift included.
    /// 15 key let go: as 9, sent since version 2 to the window that got the key, even when another is in front by then.
    Event(Event),
    /// 10: `u32` number of the menu item that was chosen.
    Command(u32),
    /// 11: about once a second.
    Tick,
    /// 12: the user wants the window closed, but there is unsaved work. Answer with `Close`, or ask the user.
    CloseRequest,
    /// 13: text, the contents of the clipboard. Sent when they have changed, before the event that may need them.
    Clipboard(String),
    /// 14: the last frame is on the screen.
    Shown,
}

#[derive(Clone, Debug, PartialEq)]
pub enum FromProgram {
    /// 1: `i32` width and height it was drawn for, then `i32` x, y, width and height of what changed.
    Frame { w: i32, h: i32, x: i32, y: i32, dw: i32, dh: i32 },
    /// 2: text for the title bar.
    Title(String),
    /// 3: `i32` width and height the contents would like to have.
    Size { w: i32, h: i32 },
    /// 4: `u32` number of menus; each is its name, `u32` number of items; each item is its label ("-" is a line),
    /// `u32` character of its shortcut or 0, and `u32` number, below 1000. Shortcuts are used with cmd, in lower case.
    Menus(Vec<(String, Vec<MenuItem>)>),
    /// 5: a notice in the corner of the screen.
    Toast(String),
    /// 6: new contents for the clipboard.
    Clipboard(String),
    /// 7: open this file or folder with the program that is meant for it; or start an installed program, given its
    /// `.desktop` file in `/usr/share/applications`.
    Open(String),
    /// 8: close the window now.
    Close,
    /// 9: `bool` there is unsaved work, so ask with `CloseRequest` before closing. Without it the window just closes.
    Unsaved(bool),
}

const NAMED: [(u32, Key); 13] = [(0x11_0001, Key::Enter), (0x11_0002, Key::Backspace), (0x11_0003, Key::Tab), (0x11_0004, Key::Esc), (0x11_0005, Key::Left), (0x11_0006, Key::Right), (0x11_0007, Key::Up),
    (0x11_0008, Key::Down), (0x11_0009, Key::Home), (0x11_000a, Key::End), (0x11_000b, Key::PgUp), (0x11_000c, Key::PgDn), (0x11_000d, Key::Delete)];

/// A character is itself. The rest lie above every character, from 0x110001: enter, backspace, tab, escape,
/// left, right, up, down, home, end, page up, page down, delete; F1 is 0x110101, F2 0x110102 and so on.
pub fn key_code(k: Key) -> u32 {
    match k { Key::Char(c) => c as u32, Key::F(n) => 0x11_0100 + n as u32, k => NAMED.iter().find(|n| n.1 == k).map_or(0, |n| n.0) }
}
pub fn key_of(c: u32) -> Option<Key> {
    match c { 0x11_0101..=0x11_0118 => Some(Key::F((c - 0x11_0100) as u8)), c => char::from_u32(c).map(Key::Char).or_else(|| NAMED.iter().find(|n| n.0 == c).map(|n| n.1)) }
}
fn mods(m: Mods) -> u8 { m.shift as u8 | (m.ctrl as u8) << 1 | (m.cmd as u8) << 2 }
fn mods_of(b: u8) -> Mods { Mods { shift: b & 1 != 0, ctrl: b & 2 != 0, cmd: b & 4 != 0 } }

struct Out(Vec<u8>);
impl Out {
    fn new(kind: u8) -> Self { Out(vec![0, 0, 0, 0, kind]) }
    fn u8(mut self, v: u8) -> Self { self.0.push(v); self }
    fn u32(mut self, v: u32) -> Self { self.0.extend(v.to_le_bytes()); self }
    fn i32(self, v: i32) -> Self { self.u32(v as u32) }
    fn text(self, s: &str) -> Self { let mut o = self.u32(s.len() as u32); o.0.extend(s.as_bytes()); o }
    fn end(mut self) -> Vec<u8> { let n = (self.0.len() - 5) as u32; self.0[..4].copy_from_slice(&n.to_le_bytes()); self.0 }
}

struct In<'a>(&'a [u8]);
impl In<'_> {
    fn u8(&mut self) -> Option<u8> { let (a, b) = self.0.split_first()?; self.0 = b; Some(*a) }
    fn u32(&mut self) -> Option<u32> { let (a, b) = self.0.split_first_chunk::<4>()?; self.0 = b; Some(u32::from_le_bytes(*a)) }
    fn i32(&mut self) -> Option<i32> { self.u32().map(|v| v as i32) }
    fn bool(&mut self) -> Option<bool> { self.u8().map(|v| v != 0) }
    fn text(&mut self) -> Option<String> {
        let n = self.u32()? as usize;
        if n > self.0.len() { return None }
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        Some(String::from_utf8_lossy(a).into_owned())
    }
}

/// A message as bytes, and back. `read` gives `None` for one that is unknown or damaged.
pub trait Message: Sized {
    fn write(&self) -> Vec<u8>;
    fn read(kind: u8, body: &[u8]) -> Option<Self>;
}

impl Message for ToProgram {
    fn write(&self) -> Vec<u8> {
        match self {
            ToProgram::Hello { version } => Out::new(1).u32(*version),
            ToProgram::Resize { w, h } => Out::new(2).i32(*w).i32(*h),
            ToProgram::Look { dark, accent, utc_offset, lang } => Out::new(3).u8(*dark as u8).u32(*accent).i32(*utc_offset).text(lang),
            ToProgram::Event(e) => match *e {
                Event::Down { x, y, clicks, right, mods: m } => Out::new(4).i32(x).i32(y).u32(clicks).u8(right as u8).u8(mods(m)),
                Event::Up { x, y } => Out::new(5).i32(x).i32(y),
                Event::Move { x, y, held } => Out::new(6).i32(x).i32(y).u8(held as u8),
                Event::Leave => Out::new(7),
                Event::Wheel { x, y, dy } => Out::new(8).i32(x).i32(y).i32(dy),
                Event::Key { key, mods: m } => Out::new(9).u32(key_code(key)).u8(mods(m)),
                Event::KeyUp { key, mods: m } => Out::new(15).u32(key_code(key)).u8(mods(m)),
            },
            ToProgram::Command(c) => Out::new(10).u32(*c),
            ToProgram::Tick => Out::new(11),
            ToProgram::CloseRequest => Out::new(12),
            ToProgram::Clipboard(s) => Out::new(13).text(s),
            ToProgram::Shown => Out::new(14),
        }.end()
    }
    fn read(kind: u8, body: &[u8]) -> Option<Self> {
        let mut i = In(body);
        Some(match kind {
            1 => ToProgram::Hello { version: i.u32()? },
            2 => ToProgram::Resize { w: i.i32()?, h: i.i32()? },
            3 => ToProgram::Look { dark: i.bool()?, accent: i.u32()?, utc_offset: i.i32()?, lang: i.text()? },
            4 => ToProgram::Event(Event::Down { x: i.i32()?, y: i.i32()?, clicks: i.u32()?, right: i.bool()?, mods: mods_of(i.u8()?) }),
            5 => ToProgram::Event(Event::Up { x: i.i32()?, y: i.i32()? }),
            6 => ToProgram::Event(Event::Move { x: i.i32()?, y: i.i32()?, held: i.bool()? }),
            7 => ToProgram::Event(Event::Leave),
            8 => ToProgram::Event(Event::Wheel { x: i.i32()?, y: i.i32()?, dy: i.i32()? }),
            9 => ToProgram::Event(Event::Key { key: key_of(i.u32()?)?, mods: mods_of(i.u8()?) }),
            10 => ToProgram::Command(i.u32()?),
            11 => ToProgram::Tick,
            12 => ToProgram::CloseRequest,
            13 => ToProgram::Clipboard(i.text()?),
            14 => ToProgram::Shown,
            15 => ToProgram::Event(Event::KeyUp { key: key_of(i.u32()?)?, mods: mods_of(i.u8()?) }),
            _ => return None,
        })
    }
}

impl Message for FromProgram {
    fn write(&self) -> Vec<u8> {
        match self {
            FromProgram::Frame { w, h, x, y, dw, dh } => [w, h, x, y, dw, dh].into_iter().fold(Out::new(1), |o, v| o.i32(*v)),
            FromProgram::Title(s) => Out::new(2).text(s),
            FromProgram::Size { w, h } => Out::new(3).i32(*w).i32(*h),
            FromProgram::Menus(m) => m.iter().fold(Out::new(4).u32(m.len() as u32), |o, (name, items)| items.iter().fold(o.text(name).u32(items.len() as u32), |o, i| o.text(&i.label).u32(i.key.map_or(0, |c| c as u32)).u32(i.cmd))),
            FromProgram::Toast(s) => Out::new(5).text(s),
            FromProgram::Clipboard(s) => Out::new(6).text(s),
            FromProgram::Open(s) => Out::new(7).text(s),
            FromProgram::Close => Out::new(8),
            FromProgram::Unsaved(b) => Out::new(9).u8(*b as u8),
        }.end()
    }
    fn read(kind: u8, body: &[u8]) -> Option<Self> {
        let mut i = In(body);
        Some(match kind {
            1 => FromProgram::Frame { w: i.i32()?, h: i.i32()?, x: i.i32()?, y: i.i32()?, dw: i.i32()?, dh: i.i32()? },
            2 => FromProgram::Title(i.text()?),
            3 => FromProgram::Size { w: i.i32()?, h: i.i32()? },
            4 => {
                let mut menus = vec![];
                for _ in 0..i.u32()? {
                    let (name, mut items) = (i.text()?, vec![]);
                    for _ in 0..i.u32()? { items.push(MenuItem { label: i.text()?, key: char::from_u32(i.u32()?).filter(|c| *c != '\0'), cmd: i.u32()? }) }
                    menus.push((name, items));
                }
                FromProgram::Menus(menus)
            }
            5 => FromProgram::Toast(i.text()?),
            6 => FromProgram::Clipboard(i.text()?),
            7 => FromProgram::Open(i.text()?),
            8 => FromProgram::Close,
            9 => FromProgram::Unsaved(i.bool()?),
            _ => return None,
        })
    }
}

/// Bytes that have arrived, taken apart into messages.
#[derive(Default)]
pub struct Inbox { buf: Vec<u8>, at: usize }
impl Inbox {
    pub fn push(&mut self, b: &[u8]) { if self.at > 0 { self.buf.drain(..self.at); self.at = 0 } self.buf.extend_from_slice(b) }
    /// The next whole message; unknown ones are passed over. An error means the other side cannot be understood any more.
    pub fn next<M: Message>(&mut self) -> Result<Option<M>, ()> {
        loop {
            let b = &self.buf[self.at..];
            let Some((len, rest)) = b.split_first_chunk::<4>() else { return Ok(None) };
            let len = u32::from_le_bytes(*len) as usize;
            if len > MAX { return Err(()) }
            if rest.len() < len + 1 { return Ok(None) }
            let m = M::read(rest[0], &rest[1..=len]);
            self.at += 5 + len;
            if m.is_some() { return Ok(m) }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::item;

    #[test] fn messages_survive_the_trip() {
        let m = Mods { shift: true, ctrl: false, cmd: true };
        let to = [ToProgram::Hello { version: 1 }, ToProgram::Resize { w: 640, h: -1 }, ToProgram::Look { dark: true, accent: 0xff2f6fed, utc_offset: 7, lang: "id".into() },
            ToProgram::Event(Event::Down { x: 1, y: 2, clicks: 3, right: true, mods: m }), ToProgram::Event(Event::Up { x: 5, y: 6 }), ToProgram::Event(Event::Move { x: 7, y: 8, held: true }), ToProgram::Event(Event::Leave),
            ToProgram::Event(Event::Wheel { x: 1, y: 1, dy: -2 }), ToProgram::Event(Event::Key { key: Key::F(12), mods: m }), ToProgram::Event(Event::Key { key: Key::Char('é'), mods: m }), ToProgram::Command(9),
            ToProgram::Tick, ToProgram::CloseRequest, ToProgram::Clipboard("a\tb\n".into()), ToProgram::Shown, ToProgram::Event(Event::KeyUp { key: Key::Left, mods: m })];
        let from = [FromProgram::Frame { w: 1, h: 2, x: 3, y: 4, dw: 5, dh: 6 }, FromProgram::Title("Buku".into()), FromProgram::Size { w: 9, h: 8 },
            FromProgram::Menus(vec![("Berkas".into(), vec![item("Simpan", Some('s'), 1), item("-", None, 0)]), ("Ubah".into(), vec![])]), FromProgram::Toast("x".into()), FromProgram::Clipboard(String::new()),
            FromProgram::Open("/home".into()), FromProgram::Close, FromProgram::Unsaved(true)];
        fn trip<M: Message + PartialEq + std::fmt::Debug>(all: &[M]) {
            let bytes: Vec<u8> = [vec![2, 0, 0, 0, 200, 1, 2]].into_iter().chain(all.iter().map(|m| m.write())).flatten().collect();
            let (mut i, mut got) = (Inbox::default(), vec![]);
            // In pieces, as a socket may deliver them, and after a message nobody knows.
            for p in bytes.chunks(7) { i.push(p); while let Some(m) = i.next::<M>().unwrap() { got.push(m) } }
            assert_eq!(got, all);
            // Cut short, none of them may panic.
            for m in all { let b = m.write(); for n in 5..b.len() { M::read(b[4], &b[5..n]); } }
        }
        trip(&to);
        trip(&from);
        for k in NAMED.iter().map(|n| n.1).chain([Key::Char('a'), Key::Char('\u{10ffff}'), Key::F(1)]) { assert_eq!(key_of(key_code(k)), Some(k)) }
        let mut i = Inbox::default();
        i.push(&[255; 9]);
        assert!(i.next::<ToProgram>().is_err());
    }
}
