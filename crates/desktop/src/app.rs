//! What a window's contents have to provide, and what they can ask of the desktop.
use crate::{gfx::*, saver};
pub use crate::lang::{tr, trf};
use std::cell::Cell;
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum AppKind { Files, Terminal, Editor, Calc, Monitor, Network, Remote, Settings, About }

impl AppKind {
    pub const DOCK: [AppKind; 7] = [AppKind::Files, AppKind::Terminal, AppKind::Editor, AppKind::Calc, AppKind::Monitor, AppKind::Network, AppKind::Settings];
    pub fn name(self) -> &'static str {
        tr(match self {
            AppKind::Files => "Berkas", AppKind::Terminal => "Terminal", AppKind::Editor => "Editor Teks", AppKind::Calc => "Kalkulator",
            AppKind::Monitor => "Monitor Aktivitas", AppKind::Network => "Jaringan", AppKind::Remote => "Layar Jauh", AppKind::Settings => "Pengaturan", AppKind::About => "Tentang",
        })
    }
    /// Asking for a new one shows the one there is. A remote screen is opened by its address, so there is no plain new one either.
    pub fn single_window(self) -> bool { matches!(self, AppKind::Calc | AppKind::Monitor | AppKind::Network | AppKind::Remote | AppKind::Settings | AppKind::About) }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Key { Char(char), Enter, Backspace, Tab, Esc, Left, Right, Up, Down, Home, End, PgUp, PgDn, Delete, F(u8) }

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Mods { pub shift: bool, pub ctrl: bool, pub cmd: bool }

#[derive(Clone, Copy, Debug)]
pub enum Event {
    Down { x: i32, y: i32, clicks: u32, right: bool, mods: Mods },
    Up { x: i32, y: i32 },
    /// Pointer moved; `held` while the button that went down in this window is still down.
    Move { x: i32, y: i32, held: bool },
    Leave,
    Wheel { x: i32, y: i32, dy: i32 },
    Key { key: Key, mods: Mods },
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Power { Off, Reboot, Logout }

pub enum Action { Open(AppKind, Option<PathBuf>), Show(AppKind, Box<dyn App>), Close, Toast(String), SettingsChanged, Restart, /** Show the first of the app's own menus at the pointer. */ ContextMenu }

pub struct Cx<'a> { pub actions: Vec<Action>, pub clipboard: &'a mut String, pub settings: &'a mut Settings }

impl Cx<'_> {
    pub fn toast(&mut self, s: impl Into<String>) { self.actions.push(Action::Toast(s.into())) }
    pub fn close(&mut self) { self.actions.push(Action::Close) }
}

pub struct MenuItem { pub label: String, pub key: Option<char>, pub cmd: u32 }
pub fn item(label: &str, key: Option<char>, cmd: u32) -> MenuItem { MenuItem { label: label.into(), key, cmd } }
pub fn separator() -> MenuItem { item("-", None, 0) }
pub type Menu = (&'static str, Vec<MenuItem>);

pub trait App {
    fn title(&self) -> String;
    fn draw(&mut self, c: &mut Canvas);
    /// Returns true when the contents need repainting.
    fn event(&mut self, e: Event, cx: &mut Cx) -> bool;
    /// A key as the keyboard sends it, before it means anything here. True keeps it from being used in any other way.
    /// Releases go to every window, so that no key stays down in one that has lost the focus.
    fn raw_key(&mut self, _code: u16, _down: bool) -> bool { false }
    fn menus(&self) -> Vec<Menu> { Vec::new() }
    fn command(&mut self, _cmd: u32, _cx: &mut Cx) -> bool { false }
    fn resized(&mut self, _w: i32, _h: i32) {}
    /// Called about once a second.
    fn tick(&mut self) -> bool { false }
    /// A descriptor to wait on, and what to do when it is readable.
    fn fd(&self) -> Option<i32> { None }
    fn readable(&mut self, _cx: &mut Cx) -> bool { false }
    /// Asked before closing: false keeps the window open (it should then ask the user).
    fn may_close(&mut self) -> bool { true }
}

#[derive(Clone, PartialEq, Debug)]
pub struct Settings {
    pub dark: bool, pub accent: usize, pub wallpaper: usize, pub utc_offset: i32, pub lang: usize,
    /// After so many minutes without input the screen saver starts, and the screen is locked if `autolock` is on.
    pub idle: u32, pub autolock: bool, pub saver: saver::Kind,
}

impl Default for Settings { fn default() -> Self { Settings { dark: false, accent: 0, wallpaper: 0, utc_offset: 7, lang: 0, idle: 10, autolock: true, saver: saver::Kind::Clock } } }

/// The choices for `Settings::idle`.
pub const IDLE: [u32; 9] = [1, 2, 3, 5, 10, 15, 20, 30, 60];
pub const ACCENTS: [Color; 6] = [0xff2f6fed, 0xff8b54d9, 0xffd9487d, 0xffe0692f, 0xff2f9e5b, 0xff6b7280];

pub fn home() -> PathBuf { std::env::var_os("HOME").map_or_else(|| PathBuf::from("/"), PathBuf::from) }

impl Settings {
    fn path() -> PathBuf { home().join(".config/desktop.conf") }
    /// The user's own choices, or else those made when the computer was set up.
    pub fn load() -> Self { std::fs::read_to_string(Self::path()).or_else(|_| std::fs::read_to_string("/etc/desktop.conf")).map(|s| Self::parse(&s)).unwrap_or_default() }
    pub fn parse(text: &str) -> Self {
        let mut s = Settings::default();
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            if k.trim() == "language" { if let Some(i) = crate::lang::LANGS.iter().position(|l| l.0 == v.trim()) { s.lang = i } continue }
            if k.trim() == "screensaver" { if let Some(x) = saver::KINDS.iter().find(|x| x.1 == v.trim()) { s.saver = x.0 } continue }
            let n: i32 = v.trim().parse().unwrap_or(-99);
            match k.trim() {
                "dark" => s.dark = n == 1,
                "accent" if (0..ACCENTS.len() as i32).contains(&n) => s.accent = n as usize,
                "wallpaper" if (0..crate::wallpaper::NAMES.len() as i32).contains(&n) => s.wallpaper = n as usize,
                "utc_offset" if (-12..=14).contains(&n) => s.utc_offset = n,
                "idle_minutes" if IDLE.contains(&(n as u32)) => s.idle = n as u32,
                "autolock" => s.autolock = n != 0,
                _ => {}
            }
        }
        s
    }
    pub fn serialize(&self) -> String {
        let saver = saver::KINDS.iter().find(|k| k.0 == self.saver).map_or("", |k| k.1);
        format!("dark={}\naccent={}\nwallpaper={}\nutc_offset={}\nlanguage={}\nidle_minutes={}\nautolock={}\nscreensaver={saver}\n", self.dark as i32, self.accent, self.wallpaper, self.utc_offset, crate::lang::LANGS[self.lang].0, self.idle, self.autolock as i32)
    }
    pub fn save(&self) -> std::io::Result<()> { write_atomic(&Self::path(), self.serialize().as_bytes()) }
}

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
    pub fn new(s: &Settings) -> Self {
        let accent = ACCENTS[s.accent];
        if s.dark {
            Theme { dark: true, accent, bg: 0xff1e1f22, panel: 0xff27282c, bar: 0xff2e2f34, text: 0xffececee, dim: 0xffa0a2a8,
                    line: 0xff3b3d43, hover: 0x18ffffff, field: 0xff37393f, glass: 0xb026272b }
        } else {
            Theme { dark: false, accent, bg: 0xffffffff, panel: 0xfff3f3f5, bar: 0xffebebee, text: 0xff1c1d20, dim: 0xff686a71,
                    line: 0xffd9d9de, hover: 0x10000000, field: 0xffffffff, glass: 0xa8f6f6f8 }
        }
    }
}

thread_local!(static THEME: Cell<Theme> = Cell::new(Theme::new(&Settings::default())));
pub fn theme() -> Theme { THEME.get() }
/// Colours and language, as chosen.
pub fn set_theme(s: &Settings) { THEME.set(Theme::new(s)); crate::lang::set_lang(s.lang) }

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

pub fn now_secs() -> i64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64) }
