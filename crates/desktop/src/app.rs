// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! What a window's contents have to provide, and what they can ask of the desktop.
use crate::{gfx::*, saver};
pub use crate::lang::{tr, trf};
pub use kit::ui::{button, civil, home, human, item, now_secs, separator, theme, write_atomic, Event, Key, MenuItem, Mods, Theme, ACCENTS};
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum AppKind {
    Files, Terminal, Editor, Calc, Monitor, Network, Remote, Settings, About, Packages,
    /// An installed program, by its place in the list of `programs`.
    Ext(u16),
}

impl AppKind {
    const OWN: [AppKind; 7] = [AppKind::Files, AppKind::Terminal, AppKind::Editor, AppKind::Calc, AppKind::Monitor, AppKind::Network, AppKind::Settings];
    /// What is always in the dock: the programs of the desktop itself, and those that were installed.
    pub fn dock() -> Vec<AppKind> { let mut v = Self::OWN.to_vec(); v.extend(crate::programs::shown()); v }
    /// Everything that can be started.
    pub fn all() -> Vec<AppKind> { let mut v = Self::dock(); v.push(AppKind::Packages); v }
    pub fn name(self) -> &'static str {
        tr(match self {
            AppKind::Ext(i) => return crate::programs::name(i),
            AppKind::Files => "Berkas", AppKind::Terminal => "Terminal", AppKind::Editor => "Editor Teks", AppKind::Calc => "Kalkulator",
            AppKind::Monitor => "Monitor Aktivitas", AppKind::Network => "Jaringan", AppKind::Remote => "Layar Jauh", AppKind::Settings => "Pengaturan", AppKind::About => "Tentang", AppKind::Packages => "Program Terpasang",
        })
    }
    /// Asking for a new one shows the one there is. A remote screen is opened by its address, so there is no plain new one either.
    pub fn single_window(self) -> bool {
        match self { AppKind::Calc | AppKind::Monitor | AppKind::Network | AppKind::Remote | AppKind::Settings | AppKind::About => true, AppKind::Ext(i) => crate::programs::get(i).is_some_and(|p| p.single_window), _ => false }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Power { Off, Reboot, Logout }

pub enum Action {
    Open(AppKind, Option<PathBuf>), Show(AppKind, Box<dyn App>), Close, Toast(String), SettingsChanged, Restart,
    /// The window's contents would like this size.
    Size(i32, i32),
    /// The menu bar is out of date.
    MenusChanged,
    /// Show the first of the app's own menus at the pointer.
    ContextMenu,
}

pub struct Cx<'a> { pub actions: Vec<Action>, pub clipboard: &'a mut String, pub settings: &'a mut Settings }

impl Cx<'_> {
    pub fn toast(&mut self, s: impl Into<String>) { self.actions.push(Action::Toast(s.into())) }
    pub fn close(&mut self) { self.actions.push(Action::Close) }
}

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
    /// Something is on its way that must not wait for the next event.
    fn busy(&self) -> bool { false }
    /// Called on every turn of the main loop while `busy`.
    fn idle(&mut self, _cx: &mut Cx) -> bool { false }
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

/// Colours and language, as chosen.
pub fn set_theme(s: &Settings) { kit::ui::set_theme(Theme::new(s.dark, ACCENTS[s.accent])); crate::lang::set_lang(s.lang) }
