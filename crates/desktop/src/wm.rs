// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! Windows, menu bar, dock, launcher, and the compositor that puts them on screen.
use crate::{app::*, apps, gate::{explain, Gate, Out, System, TABIK_PUN}, gfx::*, icons, lang, programs, saver::{Kind, Saver}, siger, wallpaper};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub const BAR_H: i32 = 28;
const TITLE_H: i32 = 38;
const RADIUS: i32 = 11;
const SHADOW: i32 = 42;
const GRIP: i32 = 6;
const DOCK_ICON: f32 = 50.0;
const DOCK_ZOOM: f32 = 24.0;
const DOCK_REACH: f32 = 130.0;
const DOCK_PAD: i32 = 9;
const DOCK_GAP: i32 = 8;
const DOCK_STRIP: i32 = 150;
const MIN_W: i32 = 260;
const MIN_H: i32 = 180;
const ANIM: Duration = Duration::from_millis(190);
const TOAST: Duration = Duration::from_secs(4);
const GREETING: Duration = Duration::from_millis(3500);

#[derive(Clone, Copy, PartialEq)]
enum Motion { Open, Minimize, Restore }

struct Win {
    id: u32, kind: AppKind, rect: Rect, app: Box<dyn App>, surf: Canvas, stale: bool, minimized: bool,
    /// Where to go back to after zooming or tiling.
    restore: Option<Rect>,
    motion: Option<(Motion, Instant)>,
}

#[derive(Clone, Copy, PartialEq)]
enum Drag { None, Move { id: u32, dx: i32, dy: i32 }, Resize { id: u32, left: bool, right: bool, bottom: bool, from: Rect, x: i32, y: i32 }, Content { id: u32 } }

struct OpenMenu { index: usize, rect: Rect, hover: Option<usize>, /** Opened at the pointer, not from the bar. */ popup: bool }

struct Launcher { query: String, files: Vec<PathBuf>, hits: Vec<Hit>, sel: usize }
#[derive(Clone)]
enum Hit { App(AppKind), File(PathBuf), Sum(String) }

pub struct Desktop {
    pub w: i32, pub h: i32,
    pub frame: Canvas,
    wall: Canvas,
    wins: Vec<Win>, // back to front
    next_id: u32,
    dirty: Rect,
    settings: Settings,
    clipboard: String,
    mouse: (i32, i32),
    mods: Mods,
    /// Keys that are down, and the window that was told.
    down: Vec<(Key, u32)>,
    drag: Drag,
    last_down: (Instant, i32, i32, u32),
    hovered: Option<u32>,
    dock_hot: bool,
    menu: Option<OpenMenu>,
    launcher: Option<Launcher>,
    confirm: Option<Power>,
    toasts: Vec<(String, Instant)>,
    /// Shown for a moment to who has just logged in, or until they do something.
    greeting: Option<(String, Instant)>,
    clock: String,
    last_tick: Instant,
    /// The wizard, login or lock screen. While there is one, nothing else is shown or gets any input.
    gate: Option<Gate>,
    /// On the screen instead of everything else while nobody is there.
    saver: Option<Saver>,
    pub last_input: Instant,
    sys: Option<Arc<dyn System>>,
    /// What happened to an update at this start; shown to the first who logs in.
    pub news: Option<String>,
    /// Looks for updates while somebody is logged in.
    pub watch: Option<apps::update::Watch>,
    user: String,
    pub on_power: Box<dyn Fn(Power)>,
    pub save_settings: bool,
}

// Menu commands handled here rather than by the application.
const SYS: u32 = 1000;
const C_ABOUT: u32 = SYS; const C_SETTINGS: u32 = SYS + 1; const C_REBOOT: u32 = SYS + 2; const C_OFF: u32 = SYS + 3;
const C_QUIT: u32 = SYS + 4; const C_MIN: u32 = SYS + 5; const C_ZOOM: u32 = SYS + 6; const C_CLOSE: u32 = SYS + 7;
const C_LEFT: u32 = SYS + 8; const C_RIGHT: u32 = SYS + 9; const C_NEW: u32 = SYS + 10; const C_FIND: u32 = SYS + 11;
const C_LOCK: u32 = SYS + 12; const C_LOGOUT: u32 = SYS + 13;

impl Desktop {
    pub fn new(w: i32, h: i32, settings: Settings) -> Self {
        set_theme(&settings);
        programs::scan();
        let now = Instant::now();
        let mut d = Desktop {
            w, h, frame: Canvas::new(w, h), wall: wallpaper::draw(settings.wallpaper, w, h), wins: vec![], next_id: 1, dirty: rect(0, 0, w, h),
            settings, clipboard: String::new(), mouse: (w / 2, h / 2), mods: Mods::default(), down: vec![], drag: Drag::None, last_down: (now, -99, -99, 0),
            hovered: None, dock_hot: false, menu: None, launcher: None, confirm: None, toasts: vec![], greeting: None, clock: String::new(), last_tick: now,
            gate: None, saver: None, last_input: now, sys: None, news: None, watch: None, user: String::new(), on_power: Box::new(|_| {}), save_settings: true,
        };
        d.clock = d.clock_text();
        d
    }

    /// The screen has a new size: refit what was fitted to the old one and keep the rest in reach.
    pub fn resize(&mut self, w: i32, h: i32) {
        if (w, h) == (self.w, self.h) { return }
        let old = self.work_area();
        self.close_menu();
        self.drag = Drag::None;
        self.dock_hot = false;
        (self.w, self.h) = (w, h);
        self.frame = Canvas::new(w, h);
        self.wall = wallpaper::draw(self.settings.wallpaper, w, h);
        self.mouse = (self.mouse.0.min(w - 1), self.mouse.1.min(h - 1));
        let a = self.work_area();
        let keep = |r: Rect| {
            let (rw, rh) = (r.w.min(a.w), r.h.min(a.h));
            rect(r.x.clamp(0, a.w - rw), r.y.clamp(a.y, a.bottom() - rh), rw, rh)
        };
        for i in 0..self.wins.len() {
            let r = self.wins[i].rect;
            let tiled = self.wins[i].restore.is_some() && r.h == old.h;
            let new = if tiled && r.w == old.w { a }
                else if tiled && r.w == old.w / 2 { rect(if r.x > 0 { a.w / 2 } else { 0 }, a.y, a.w / 2, a.h) }
                else { keep(r) };
            self.wins[i].restore = self.wins[i].restore.map(keep);
            self.place(i, new);
        }
        if let Some(s) = &mut self.saver { *s = Saver::new(s.off(), self.frame.bounds()) }
        self.redraw_all();
    }

    fn damage(&mut self, r: Rect) { self.dirty = self.dirty.union(&r.intersect(&rect(0, 0, self.w, self.h))) }
    fn damage_all(&mut self) { self.dirty = rect(0, 0, self.w, self.h) }
    fn outer(r: Rect) -> Rect { rect(r.x - SHADOW, r.y - SHADOW, r.w + 2 * SHADOW, r.h + 2 * SHADOW + 14) }
    fn index(&self, id: u32) -> Option<usize> { self.wins.iter().position(|w| w.id == id) }
    fn focused(&self) -> Option<usize> { self.wins.iter().rposition(|w| !w.minimized) }
    fn work_area(&self) -> Rect { rect(0, BAR_H, self.w, self.h - BAR_H) }

    fn clock_text(&self) -> String {
        let (time, date) = lang::now(self.settings.utc_offset);
        format!("{date}  {time}")
    }

    // ---- windows -------------------------------------------------------------------------

    pub fn open(&mut self, kind: AppKind, path: Option<PathBuf>) {
        if kind.single_window() {
            if let Some(i) = self.wins.iter().position(|w| w.kind == kind) { return self.raise(i) }
        }
        match apps::create(kind, path) { Ok(a) => self.show(kind, a), Err(e) => self.toast(e) }
    }

    /// Put a program in a new window.
    pub fn show(&mut self, kind: AppKind, app: Box<dyn App>) {
        let (cw, ch) = apps::default_size(kind);
        let area = self.work_area();
        let (w, h) = (cw.min(area.w - 20), (ch + TITLE_H).min(area.h - 100));
        let n = (self.next_id as i32 - 1) % 6;
        let r = rect(((area.w - w) / 2 + (n - 1) * 34).clamp(0, area.w - w), (area.y + (area.h - 90 - h) / 2 + (n - 1) * 26).min(self.h - 84 - h).max(area.y + 4), w, h); // clear of the dock
        self.wins.push(Win { id: self.next_id, kind, rect: r, app, surf: Canvas::new(1, 1), stale: true, minimized: false, restore: None, motion: Some((Motion::Open, Instant::now())) });
        self.next_id += 1;
        let i = self.wins.len() - 1;
        self.wins[i].app.resized(r.w, r.h - TITLE_H);
        self.focus_changed();
        self.damage(Self::outer(r));
        self.damage_chrome();
    }

    fn damage_chrome(&mut self) { self.damage(rect(0, 0, self.w, BAR_H)); self.damage(rect(0, self.h - DOCK_STRIP, self.w, DOCK_STRIP)) }

    /// Title bars show focus, so the old and the new front window both need repainting.
    fn focus_changed(&mut self) { for w in &mut self.wins { w.stale = true } }

    fn raise(&mut self, i: usize) {
        let mut w = self.wins.remove(i);
        if w.minimized { w.minimized = false; w.motion = Some((Motion::Restore, Instant::now())) }
        let r = Self::outer(w.rect);
        self.wins.push(w);
        self.focus_changed();
        self.damage(r);
        self.damage_chrome();
    }

    fn minimize(&mut self, i: usize) {
        let mut w = self.wins.remove(i);
        w.minimized = true;
        w.motion = Some((Motion::Minimize, Instant::now()));
        let r = Self::outer(w.rect);
        self.wins.insert(0, w);
        self.focus_changed();
        self.damage(r);
        self.damage_chrome();
    }

    fn close(&mut self, i: usize) {
        if !self.wins[i].app.may_close() {
            self.wins[i].stale = true;
            return self.raise(i);
        }
        self.remove(i);
    }

    fn remove(&mut self, i: usize) {
        let w = self.wins.remove(i);
        if matches!(self.drag, Drag::Move { id, .. } | Drag::Resize { id, .. } | Drag::Content { id } if id == w.id) { self.drag = Drag::None }
        self.hovered = None;
        self.focus_changed();
        self.damage(Self::outer(w.rect));
        self.damage_chrome();
    }

    fn place(&mut self, i: usize, r: Rect) {
        let old = self.wins[i].rect;
        if old == r { return }
        self.wins[i].rect = r;
        if (old.w, old.h) != (r.w, r.h) {
            self.wins[i].app.resized(r.w, r.h - TITLE_H);
            self.wins[i].stale = true;
        }
        self.damage(Self::outer(old).union(&Self::outer(r)));
    }

    fn tile(&mut self, i: usize, r: Rect) {
        let cur = self.wins[i].rect;
        if self.wins[i].restore.is_none() { self.wins[i].restore = Some(cur) }
        self.place(i, r);
    }

    fn zoom(&mut self, i: usize) {
        match self.wins[i].restore.take() {
            Some(r) => self.place(i, r),
            None => { let a = self.work_area(); self.tile(i, a) }
        }
    }

    fn half(&mut self, i: usize, right: bool) {
        let a = self.work_area();
        self.tile(i, rect(if right { a.w / 2 } else { 0 }, a.y, a.w / 2, a.h));
    }

    pub fn toast(&mut self, s: impl Into<String>) { self.toast_for(s, TOAST) }
    /// For what nobody asked for just now, such as news right after the start, which takes longer to notice.
    pub fn toast_for(&mut self, s: impl Into<String>, time: Duration) {
        self.toasts.push((s.into(), Instant::now() + time));
        if self.toasts.len() > 4 { self.toasts.remove(0); }
        self.damage(self.toast_area());
    }
    fn greet(&mut self) {
        let name = self.sys.as_ref().and_then(|s| s.users().into_iter().find(|u| u.name == self.user)).map_or(self.user.clone(), |u| u.label().to_string());
        let s = ellipsize(Face::Bold, 20.0, &format!("{}, {name}", tr("Tabik Pun")), (self.w - 120).min(520));
        self.greeting = Some((s, Instant::now() + GREETING));
    }
    fn greeting_area(&self) -> Rect {
        let w = self.greeting.as_ref().map_or(0, |g| text_width(Face::Bold, 20.0, &g.0)).max(text_width(Face::Ui, 44.0, TABIK_PUN)) + 88;
        rect((self.w - w) / 2, (self.h - 150) * 2 / 5, w, 150)
    }
    fn end_greeting(&mut self) { if self.greeting.is_some() { let r = Self::outer(self.greeting_area()); self.damage(r); self.greeting = None } }

    fn toast_area(&self) -> Rect { rect(self.w - 360, BAR_H, 360, 330) }

    /// Run something on a window's app and carry out whatever it asks for.
    fn with_app(&mut self, id: u32, f: impl FnOnce(&mut dyn App, &mut Cx) -> bool) {
        let Some(i) = self.index(id) else { return };
        let mut cx = Cx { actions: vec![], clipboard: &mut self.clipboard, settings: &mut self.settings };
        let stale = f(self.wins[i].app.as_mut(), &mut cx);
        let actions = cx.actions;
        self.wins[i].stale |= stale;
        for a in actions {
            match a {
                Action::Open(k, p) => self.open(k, p),
                Action::Show(k, a) => self.show(k, a),
                Action::Close => if let Some(i) = self.index(id) { self.remove(i) },
                Action::Toast(s) => self.toast(s),
                Action::SettingsChanged => self.apply_settings(),
                Action::Restart => { self.confirm = Some(Power::Reboot); self.damage_all() }
                Action::MenusChanged => { self.close_menu(); self.damage(rect(0, 0, self.w, BAR_H)) }
                Action::Size(w, h) => if let Some(i) = self.index(id) {
                    let (a, r) = (self.work_area(), self.wins[i].rect);
                    // The user's own choice of size counts for more.
                    if self.wins[i].restore.is_none() {
                        let (w, h) = (w.clamp(MIN_W, a.w.max(MIN_W)), (h.clamp(0, 1 << 20) + TITLE_H).clamp(MIN_H, a.h.max(MIN_H)));
                        self.place(i, rect(r.x.min(a.w - w).max(0), r.y.min(a.bottom() - h).max(a.y), w, h));
                    }
                },
                // After the system's menu and the program's come the app's own.
                Action::ContextMenu => if self.index(id).is_some() && self.index(id) == self.focused() { self.open_menu(2, Some(self.mouse)) },
            }
        }
    }

    fn apply_settings(&mut self) {
        self.show_settings();
        if self.save_settings {
            if let Err(e) = self.settings.save() { self.toast(trf("Pengaturan tidak tersimpan: {}", e)) }
        }
    }

    fn show_settings(&mut self) {
        set_theme(&self.settings);
        self.wall = wallpaper::draw(self.settings.wallpaper, self.w, self.h);
        self.clock = self.clock_text();
        self.focus_changed();
        self.damage_all();
    }

    // ---- wizard, login and lock ----------------------------------------------------------

    /// Begin with the wizard or the login screen, or straight with the user who needs no password.
    pub fn start(&mut self, sys: Arc<dyn System>) {
        self.sys = Some(sys.clone());
        let auto = sys.autologin();
        let new = sys.users().is_empty();
        self.gate = Some(if new { Gate::setup(sys, self.settings.clone()) } else { Gate::login(sys, self.settings.clone()) });
        self.damage_all();
        if let Some(u) = auto { self.gate_out(Out::Enter(u, None)) }
    }

    /// Go on as `user`, who has logged in already.
    pub fn use_accounts(&mut self, sys: Arc<dyn System>, user: &str) { (self.sys, self.user) = (Some(sys), user.into()) }
    /// The wizard, the login screen or the lock is in front.
    pub fn locked(&self) -> bool { self.gate.is_some() }

    /// Ask for the password before anything on the screen can be seen or used again.
    pub fn lock(&mut self) {
        let Some(sys) = self.sys.clone().filter(|_| self.gate.is_none()) else { return };
        self.close_menu();
        (self.drag, self.launcher, self.confirm, self.dock_hot) = (Drag::None, None, None, false);
        self.gate = Some(Gate::lock(sys, self.settings.clone(), &self.user));
        self.damage_all();
    }

    /// Nobody has been here for a while: lock the screen and start the screen saver, whichever of them is on.
    fn rest(&mut self) {
        if self.settings.autolock { self.lock() }
        if self.settings.saver == Kind::Never { return }
        self.close_menu();
        self.drag = Drag::None;
        self.saver = Some(Saver::new(self.settings.saver == Kind::Off, self.frame.bounds()));
    }

    /// Somebody is here. True if this has only brought the screen back; the key or click must then do nothing else.
    pub fn touch(&mut self) -> bool {
        self.last_input = Instant::now();
        if self.saver.take().is_none() { return false }
        self.redraw_all();
        true
    }
    /// The screen saver is on, and there is no pointer.
    pub fn resting(&self) -> bool { self.saver.is_some() }
    /// The screen itself can be switched off.
    pub fn screen_off(&self) -> bool { self.saver.as_ref().is_some_and(|s| s.off()) }

    fn gate_out(&mut self, o: Out) {
        match o {
            Out::Nothing => {}
            Out::Draw => self.damage(Gate::panel(self.w, self.h)),
            Out::Look(s) => {
                let paper = s.wallpaper != self.settings.wallpaper;
                self.settings = s;
                set_theme(&self.settings);
                if paper { self.wall = wallpaper::draw(self.settings.wallpaper, self.w, self.h) }
                self.damage_all()
            }
            Out::Enter(user, first) => {
                let Some(sys) = &self.sys else { return };
                if let Err(e) = sys.enter(&user) {
                    if let Some(g) = &mut self.gate { g.fail(explain(&e)) }
                    return self.damage_all();
                }
                self.user = user;
                self.gate = None;
                match first { Some(s) => { self.settings = s; self.apply_settings() } None => { self.settings = Settings::load(); self.show_settings() } }
                self.greet();
                if std::env::var_os("AMR_VOLATILE").is_some() { self.toast(tr("Penyimpanan tidak ditemukan. Berkas hilang saat komputer mati.")) }
                if let Some(n) = self.news.take().and_then(|n| apps::update::notice(&n)) { self.toast_for(n, Duration::from_secs(12)) }
                // By then the network is up, and the greeting is gone.
                self.watch = Some(apps::update::Watch::after(Duration::from_secs(15)));
            }
            Out::Unlock => { self.gate = None; self.redraw_all() }
            Out::Power(p) => (self.on_power)(p),
        }
    }

    // ---- menus ---------------------------------------------------------------------------

    fn menus(&self) -> Vec<(String, Vec<MenuItem>)> {
        let mut v = vec![(String::new(), vec![item(tr("Tentang Komputer Ini"), None, C_ABOUT), item(tr("Pengaturan…"), Some(','), C_SETTINGS), item(tr("Cari…"), Some(' '), C_FIND),
                                              separator(), item(tr("Mulai Ulang…"), None, C_REBOOT), item(tr("Matikan…"), None, C_OFF)])];
        if self.sys.is_some() { v[0].1.splice(3..3, [separator(), item(tr("Kunci Layar"), Some('l'), C_LOCK), item(tr("Keluar Akun…"), None, C_LOGOUT)]); }
        let Some(i) = self.focused() else {
            v.push((AppKind::Files.name().into(), vec![item(tr("Jendela Berkas Baru"), Some('n'), C_NEW)]));
            return v;
        };
        let w = &self.wins[i];
        let name = w.kind.name();
        let mut own = vec![];
        if !w.kind.single_window() { own.push(item(tr("Jendela Baru"), Some('n'), C_NEW)); own.push(separator()) }
        own.push(item(&trf("Keluar dari {}", name), Some('q'), C_QUIT));
        v.push((name.into(), own));
        v.extend(w.app.menus().into_iter().map(|(n, m)| (n.to_string(), m)));
        v.push((tr("Jendela").into(), vec![item(tr("Minimalkan"), Some('m'), C_MIN), item(tr("Perbesar"), None, C_ZOOM), item(tr("Ubin Kiri"), None, C_LEFT), item(tr("Ubin Kanan"), None, C_RIGHT),
                                       separator(), item(tr("Tutup"), Some('w'), C_CLOSE)]));
        v
    }

    fn menu_titles(&self) -> Vec<Rect> {
        let mut x = 10;
        self.menus().iter().enumerate().map(|(i, (n, _))| {
            let w = if i == 0 { 34 } else { text_width(if i == 1 { Face::Bold } else { Face::Ui }, 13.0, n) + 20 };
            x += w;
            rect(x - w, 0, w, BAR_H)
        }).collect()
    }

    fn item_h(m: &MenuItem) -> i32 { if m.label == "-" { 11 } else { 25 } }

    /// Open a menu under its title, or at a point on the screen.
    fn open_menu(&mut self, index: usize, at: Option<(i32, i32)>) {
        let t = self.menu_titles()[index];
        let items = &self.menus()[index].1;
        let w = items.iter().map(|m| text_width(Face::Ui, 13.0, &m.label) + if m.key.is_some() { 90 } else { 44 }).max().unwrap_or(0).max(170);
        let h = items.iter().map(Self::item_h).sum::<i32>() + 12;
        self.close_menu();
        let (x, y) = match at {
            None => (t.x, BAR_H + 3),
            // On the other side of the pointer where there is no room.
            Some((x, y)) => (if x + w > self.w { (x - w).max(0) } else { x }, if y + h > self.h { (y - h).max(BAR_H) } else { y }),
        };
        self.menu = Some(OpenMenu { index, rect: rect(x, y, w, h), hover: None, popup: at.is_some() });
        self.damage(rect(x - 30, 0, w + 60, y + h + 40));
        self.damage(rect(0, 0, self.w, BAR_H));
    }

    fn close_menu(&mut self) {
        if let Some(m) = self.menu.take() { self.damage(rect(m.rect.x - 30, 0, m.rect.w + 60, m.rect.bottom() + 40)); self.damage(rect(0, 0, self.w, BAR_H)) }
    }

    fn menu_hit(&self, x: i32, y: i32) -> Option<usize> {
        let m = self.menu.as_ref()?;
        if !m.rect.contains(x, y) { return None }
        let mut top = m.rect.y + 6;
        for (i, it) in self.menus()[m.index].1.iter().enumerate() {
            let h = Self::item_h(it);
            if y >= top && y < top + h { return (it.label != "-").then_some(i) }
            top += h;
        }
        None
    }

    fn command(&mut self, cmd: u32) {
        let f = self.focused();
        match (cmd, f) {
            (C_ABOUT, _) => self.open(AppKind::About, None),
            (C_SETTINGS, _) => self.open(AppKind::Settings, None),
            (C_FIND, _) => self.open_launcher(),
            (C_REBOOT, _) => { self.confirm = Some(Power::Reboot); self.damage_all() }
            (C_OFF, _) => { self.confirm = Some(Power::Off); self.damage_all() }
            (C_LOGOUT, _) => { self.confirm = Some(Power::Logout); self.damage_all() }
            (C_LOCK, _) => self.lock(),
            (C_NEW, None) => self.open(AppKind::Files, None),
            (C_NEW, Some(i)) => self.open(self.wins[i].kind, None),
            (C_QUIT, Some(i)) => {
                let kind = self.wins[i].kind;
                let ids: Vec<u32> = self.wins.iter().filter(|w| w.kind == kind).map(|w| w.id).collect();
                for id in ids { if let Some(i) = self.index(id) { self.close(i) } }
            }
            (C_MIN, Some(i)) => self.minimize(i),
            (C_ZOOM, Some(i)) => self.zoom(i),
            (C_CLOSE, Some(i)) => self.close(i),
            (C_LEFT, Some(i)) => self.half(i, false),
            (C_RIGHT, Some(i)) => self.half(i, true),
            (c, Some(i)) if c < SYS => { let id = self.wins[i].id; self.with_app(id, |a, cx| a.command(c, cx)) }
            _ => {}
        }
    }

    // ---- dock ----------------------------------------------------------------------------

    fn dock_items(&self) -> Vec<AppKind> {
        let mut v = AppKind::dock();
        for w in &self.wins { if !v.contains(&w.kind) { v.push(w.kind) } }
        v
    }

    /// The dock's box, and each icon's box, for the current pointer position.
    fn dock_layout(&self) -> (Rect, Vec<Rect>) {
        let n = self.dock_items().len();
        let rest = n as f32 * DOCK_ICON + (n as i32 - 1) as f32 * DOCK_GAP as f32;
        let x0 = (self.w as f32 - rest) / 2.0;
        let sizes: Vec<i32> = (0..n).map(|i| {
            let c = x0 + i as f32 * (DOCK_ICON + DOCK_GAP as f32) + DOCK_ICON / 2.0;
            let d = (self.mouse.0 as f32 - c).abs() / DOCK_REACH;
            let k = if self.dock_hot && d < 1.0 { 0.5 + 0.5 * (d * std::f32::consts::PI).cos() } else { 0.0 };
            (DOCK_ICON + DOCK_ZOOM * k).round() as i32
        }).collect();
        let total = sizes.iter().sum::<i32>() + (n as i32 - 1) * DOCK_GAP;
        let h = DOCK_ICON as i32 + 2 * DOCK_PAD + 4;
        let bar = rect((self.w - total) / 2 - DOCK_PAD - 3, self.h - h - 8, total + 2 * DOCK_PAD + 6, h);
        let base = bar.bottom() - DOCK_PAD - 4;
        let mut x = (self.w - total) / 2;
        (bar, sizes.iter().map(|s| { let r = rect(x, base - s, *s, *s); x += s + DOCK_GAP; r }).collect())
    }

    fn dock_click(&mut self, i: usize) {
        let kind = self.dock_items()[i];
        // Front-most window of that app; clicking again while it is in front puts it away.
        match self.wins.iter().rposition(|w| w.kind == kind) {
            Some(i) if Some(i) == self.focused() && self.wins.iter().filter(|w| w.kind == kind).count() == 1 => self.minimize(i),
            Some(_) => {
                let ids: Vec<u32> = self.wins.iter().filter(|w| w.kind == kind).map(|w| w.id).collect();
                for id in ids { if let Some(i) = self.index(id) { self.raise(i) } }
            }
            None => self.open(kind, None),
        }
    }

    // ---- launcher ------------------------------------------------------------------------

    fn open_launcher(&mut self) {
        self.close_menu();
        let mut files = vec![];
        let mut stack = vec![home()];
        while let Some(d) = stack.pop() {
            for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
                if files.len() >= 3000 { break }
                if e.file_name().to_string_lossy().starts_with('.') { continue }
                if e.file_type().is_ok_and(|t| t.is_dir()) { stack.push(e.path()) }
                files.push(e.path());
            }
        }
        self.launcher = Some(Launcher { query: String::new(), files, hits: AppKind::dock().into_iter().take(8).map(Hit::App).collect(), sel: 0 });
        self.damage(self.launcher_area());
    }
    fn launcher_rect(&self, rows: usize) -> Rect { let w = 580.min(self.w - 40); rect((self.w - w) / 2, self.h / 5, w, 56 + if rows > 0 { rows as i32 * 40 + 12 } else { 0 }) }
    fn launcher_area(&self) -> Rect { let r = self.launcher_rect(8); Self::outer(r) }

    fn search(&mut self) {
        let Some(l) = &mut self.launcher else { return };
        let q = l.query.to_lowercase();
        let mut hits: Vec<Hit> = vec![];
        if l.query.chars().any(|c| "+-*/".contains(c)) { if let Some(v) = apps::calc::eval(&l.query) { hits.push(Hit::Sum(apps::calc::format(v))) } }
        hits.extend(AppKind::all().into_iter().filter(|k| k.name().to_lowercase().contains(&q)).map(Hit::App));
        if !q.trim().is_empty() {
            hits.extend(l.files.iter().filter(|f| f.file_name().is_some_and(|n| n.to_string_lossy().to_lowercase().contains(&q))).cloned().map(Hit::File));
        }
        hits.truncate(8);
        l.hits = hits;
        l.sel = 0;
        self.damage(self.launcher_area());
    }

    fn launch(&mut self, i: usize) {
        let Some(l) = self.launcher.take() else { return };
        self.damage(self.launcher_area());
        match l.hits.get(i) {
            Some(Hit::App(k)) => self.open(*k, None),
            Some(Hit::File(p)) => { self.open(programs::opener(p), Some(p.clone())) }
            Some(Hit::Sum(s)) => { self.clipboard = s.clone(); self.toast(trf("{} disalin", &s)) }
            None => {}
        }
    }

    // ---- input ---------------------------------------------------------------------------

    pub fn set_mods(&mut self, m: Mods) { if m != self.mods { self.mods = m; self.touch(); } }

    /// Offer a key to the front window before anything else. True if that was all there is to do about it.
    pub fn raw_key(&mut self, code: u16, down: bool) -> bool {
        const TAB: u16 = 15; const L: u16 = 38;
        if !down { for w in &mut self.wins { w.app.raw_key(code, false); } return false }
        // There must always be a way back to the other windows, and to the lock.
        if self.gate.is_some() || self.confirm.is_some() || self.menu.is_some() || self.launcher.is_some() || (self.mods.cmd && matches!(code, TAB | L)) { return false }
        self.focused().is_some_and(|i| self.wins[i].app.raw_key(code, true))
    }

    pub fn key(&mut self, key: Key) {
        if self.touch() { return }
        let mods = self.mods;
        if let Some(g) = &mut self.gate { let o = g.key(key, mods, self.w, self.h); return self.gate_out(o) }
        self.end_greeting();
        if self.confirm.is_some() {
            match key { Key::Enter => self.power(true), Key::Esc => self.power(false), _ => {} }
            return;
        }
        if self.menu.is_some() { if key == Key::Esc { self.close_menu(); return } self.close_menu() }
        if mods.cmd && key == Key::Char(' ') {
            if self.launcher.take().is_some() { self.damage(self.launcher_area()) } else { self.open_launcher() }
            return;
        }
        if let Some(l) = &mut self.launcher {
            match key {
                Key::Esc => { self.launcher = None; self.damage(self.launcher_area()) }
                Key::Enter => { let s = l.sel; self.launch(s) }
                Key::Down => { l.sel = (l.sel + 1).min(l.hits.len().saturating_sub(1)); self.damage(self.launcher_area()) }
                Key::Up => { l.sel = l.sel.saturating_sub(1); self.damage(self.launcher_area()) }
                Key::Backspace => { l.query.pop(); self.search() }
                Key::Char(c) if !mods.cmd && !mods.ctrl => { l.query.push(c); self.search() }
                _ => {}
            }
            return;
        }
        if mods.cmd {
            if key == Key::Tab {
                // Bring the rearmost window forward, so that repeating it visits them all.
                if let Some(i) = self.wins.iter().position(|w| !w.minimized) { self.raise(i) }
                return;
            }
            if let Key::Char(c) = key {
                let c = c.to_ascii_lowercase();
                let cmd = self.menus().into_iter().flat_map(|m| m.1).find(|m| m.key == Some(c)).map(|m| m.cmd);
                if let Some(cmd) = cmd { return self.command(cmd) }
            }
        }
        if let Some(i) = self.focused() {
            let id = self.wins[i].id;
            if !self.down.contains(&(key, id)) { self.down.push((key, id)) }
            self.with_app(id, |a, cx| a.event(Event::Key { key, mods }, cx))
        }
    }

    /// The window that was told of the key going down is told of this too, whatever is in front by now.
    pub fn key_up(&mut self, key: Key) {
        let mods = self.mods;
        while let Some(i) = self.down.iter().position(|d| d.0 == key) {
            let (_, id) = self.down.remove(i);
            self.with_app(id, |a, cx| a.event(Event::KeyUp { key, mods }, cx));
        }
    }

    fn power(&mut self, yes: bool) {
        let p = self.confirm.take();
        self.damage_all();
        if let (true, Some(p)) = (yes, p) {
            // Unsaved work vetoes the shutdown; its window comes forward and asks.
            let ids: Vec<u32> = self.wins.iter().map(|w| w.id).collect();
            for id in ids {
                let Some(i) = self.index(id) else { continue };
                if !self.wins[i].app.may_close() { self.raise(i); return self.toast(tr("Simpan dulu dokumen yang belum disimpan.")) }
            }
            (self.on_power)(p);
        }
    }

    fn confirm_rect(&self) -> Rect { rect((self.w - 380) / 2, (self.h - 170) / 2, 380, 176) }
    fn confirm_area(&self) -> Rect { let r = self.confirm_rect(); Self::outer(rect(r.x, r.y - siger::ABOVE, r.w, r.h + siger::ABOVE)) }
    fn confirm_buttons(&self) -> (Rect, Rect) { let r = self.confirm_rect(); (rect(r.x + 24, r.bottom() - 52, 160, 32), rect(r.right() - 184, r.bottom() - 52, 160, 32)) }

    fn window_at(&self, x: i32, y: i32) -> Option<usize> {
        self.wins.iter().rposition(|w| !w.minimized && rect(w.rect.x - GRIP, w.rect.y, w.rect.w + 2 * GRIP, w.rect.h + GRIP).contains(x, y))
    }
    fn in_dock(&self, x: i32, y: i32) -> bool {
        let (bar, icons) = self.dock_layout();
        bar.contains(x, y) || (self.dock_hot && icons.iter().any(|r| r.contains(x, y))) || (y >= bar.y && x >= bar.x && x < bar.right())
    }

    pub fn pointer(&mut self, x: i32, y: i32) {
        let (x, y) = (x.clamp(0, self.w - 1), y.clamp(0, self.h - 1));
        if (x, y) == self.mouse { return }
        self.mouse = (x, y);
        if self.touch() || self.gate.is_some() { return }
        match self.drag {
            Drag::Move { id, dx, dy } => {
                let Some(i) = self.index(id) else { return };
                let mut r = self.wins[i].rect;
                if let Some(old) = self.wins[i].restore.take() {
                    // Pulling a zoomed window gives it its old size back, under the pointer.
                    r = rect(x - old.w / 2, y - dy, old.w, old.h);
                    self.drag = Drag::Move { id, dx: old.w / 2, dy };
                } else { r.x = x - dx; r.y = y - dy }
                r.y = r.y.clamp(BAR_H, self.h - 30);
                return self.place(i, r);
            }
            Drag::Resize { id, left, right, bottom, from, x: x0, y: y0 } => {
                let Some(i) = self.index(id) else { return };
                let mut r = from;
                if right { r.w = (from.w + x - x0).max(MIN_W) }
                if left { r.w = (from.w - x + x0).max(MIN_W); r.x = from.right() - r.w }
                if bottom { r.h = (from.h + y - y0).max(MIN_H) }
                self.wins[i].restore = None;
                return self.place(i, r);
            }
            Drag::Content { id } => {
                let Some(i) = self.index(id) else { return };
                let r = self.wins[i].rect;
                return self.with_app(id, |a, cx| a.event(Event::Move { x: x - r.x, y: y - r.y - TITLE_H, held: true }, cx));
            }
            Drag::None => {}
        }
        if self.confirm.is_some() { return }
        if self.launcher.is_some() {
            let hit = self.launcher_hit(x, y);
            if let (Some(l), Some(i)) = (&mut self.launcher, hit) { if l.sel != i { l.sel = i; self.damage(self.launcher_area()) } }
            return;
        }
        if let Some(m) = &self.menu {
            if let Some(i) = self.menu_titles().iter().position(|r| r.contains(x, y)) { if i != m.index { self.open_menu(i, None) } return }
            let h = self.menu_hit(x, y);
            if let Some(m) = &mut self.menu { if m.hover != h { m.hover = h; let r = m.rect; self.damage(r) } }
            return;
        }
        let hot = self.in_dock(x, y);
        if hot || self.dock_hot { self.dock_hot = hot; self.damage(rect(0, self.h - DOCK_STRIP, self.w, DOCK_STRIP)) }
        let over = if hot { None } else { self.window_at(x, y).map(|i| self.wins[i].id) };
        if over != self.hovered { if let Some(id) = self.hovered { self.with_app(id, |a, cx| a.event(Event::Leave, cx)) } self.hovered = over }
        if let Some(i) = over.and_then(|id| self.index(id)) {
            let (id, r) = (self.wins[i].id, self.wins[i].rect);
            self.with_app(id, |a, cx| a.event(Event::Move { x: x - r.x, y: y - r.y - TITLE_H, held: false }, cx));
        }
    }

    pub fn button(&mut self, down: bool, right: bool) {
        if self.touch() { return }
        let (x, y) = self.mouse;
        if let Some(g) = &mut self.gate { if down { let o = g.click(x, y, self.w, self.h); self.gate_out(o) } return }
        if down { self.end_greeting() }
        if !down {
            match std::mem::replace(&mut self.drag, Drag::None) {
                Drag::Content { id } => if let Some(i) = self.index(id) {
                    let r = self.wins[i].rect;
                    self.with_app(id, |a, cx| a.event(Event::Up { x: x - r.x, y: y - r.y - TITLE_H }, cx));
                },
                Drag::Move { id, .. } => if let Some(i) = self.index(id) {
                    if x <= 1 { self.half(i, false) } else if x >= self.w - 2 { self.half(i, true) } else if y <= 1 { self.zoom(i) }
                },
                // Press, slide to an item, let go: the menu's other way of being used.
                _ => if let Some(h) = self.menu.as_ref().and_then(|m| m.hover) { self.pick(h) },
            }
            return;
        }
        let now = Instant::now();
        let (t, lx, ly, n) = self.last_down;
        let clicks = if now - t < Duration::from_millis(400) && (x - lx).abs() < 5 && (y - ly).abs() < 5 { n + 1 } else { 1 };
        self.last_down = (now, x, y, clicks);

        if self.confirm.is_some() {
            let (no, yes) = self.confirm_buttons();
            if no.contains(x, y) { self.power(false) } else if yes.contains(x, y) { self.power(true) }
            return;
        }
        if self.launcher.is_some() {
            if let Some(i) = self.launcher_hit(x, y) { return self.launch(i) }
            let rows = self.launcher.as_ref().map_or(0, |l| l.hits.len());
            if !self.launcher_rect(rows).contains(x, y) { self.launcher = None; self.damage(self.launcher_area()) }
            return;
        }
        if self.menu.is_some() {
            if let Some(i) = self.menu_hit(x, y) { return self.pick(i) }
            if self.menu.as_ref().is_some_and(|m| m.rect.contains(x, y)) { return }
            return self.close_menu();
        }
        if y < BAR_H {
            if let Some(i) = self.menu_titles().iter().position(|r| r.contains(x, y)) { self.open_menu(i, None) }
            return;
        }
        if self.in_dock(x, y) {
            let hit = self.dock_layout().1.iter().position(|r| x >= r.x - DOCK_GAP / 2 && x < r.right() + DOCK_GAP / 2);
            if let Some(i) = hit { self.dock_click(i) }
            return;
        }
        let Some(mut i) = self.window_at(x, y) else { return };
        if Some(i) != self.focused() { self.raise(i); i = self.wins.len() - 1 }
        let (id, r) = (self.wins[i].id, self.wins[i].rect);
        // At the edge of the screen there is no outside to grab, so reach further in.
        let e = if self.wins[i].restore.is_some() { GRIP + 2 } else { 3 };
        let (l, rr, b) = (x < r.x + e, x >= r.right() - e, y >= r.bottom() - e);
        let corner = y > r.bottom() - 14 && (x < r.x + 14 || x > r.right() - 14);
        if l || rr || b || corner {
            self.drag = Drag::Resize { id, left: l || (corner && x < r.x + 14), right: rr || (corner && x > r.right() - 14), bottom: b || corner, from: r, x, y };
            return;
        }
        if y < r.y + TITLE_H {
            if let Some(b) = (0..3).find(|b| (x - r.x - 20 - b * 20).pow(2) + (y - r.y - TITLE_H / 2).pow(2) <= 81) {
                return match b { 0 => self.close(i), 1 => self.minimize(i), _ => self.zoom(i) };
            }
            if clicks == 2 { return self.zoom(i) }
            self.drag = Drag::Move { id, dx: x - r.x, dy: y - r.y };
            return;
        }
        self.drag = Drag::Content { id };
        let mods = self.mods;
        self.with_app(id, |a, cx| a.event(Event::Down { x: x - r.x, y: y - r.y - TITLE_H, clicks, right, mods }, cx));
    }

    fn pick(&mut self, i: usize) {
        let Some(m) = &self.menu else { return };
        let cmd = self.menus()[m.index].1[i].cmd;
        self.close_menu();
        self.command(cmd);
    }

    fn launcher_hit(&self, x: i32, y: i32) -> Option<usize> {
        let l = self.launcher.as_ref()?;
        let r = self.launcher_rect(l.hits.len());
        let i = (y - r.y - 62).div_euclid(40);
        (x > r.x && x < r.right() && i >= 0 && (i as usize) < l.hits.len()).then_some(i as usize)
    }

    pub fn wheel(&mut self, dy: i32) {
        let (x, y) = self.mouse;
        if self.touch() || self.gate.is_some() || self.launcher.is_some() || self.confirm.is_some() || self.menu.is_some() { return }
        if let Some(i) = self.window_at(x, y) {
            let (id, r) = (self.wins[i].id, self.wins[i].rect);
            self.with_app(id, |a, cx| a.event(Event::Wheel { x: x - r.x, y: y - r.y - TITLE_H, dy }, cx));
        }
    }

    // ---- event loop hooks ----------------------------------------------------------------

    pub fn fds(&self) -> Vec<(u32, i32)> { self.wins.iter().filter_map(|w| Some((w.id, w.app.fd()?))).collect() }
    pub fn readable(&mut self, id: u32) { self.with_app(id, |a, cx| a.readable(cx)) }
    /// How long to wait for input when not busy, in milliseconds as for `poll`.
    pub fn wait(&self) -> i32 { self.saver.as_ref().map_or(400, |s| s.wait()) }
    pub fn busy(&self) -> bool {
        if let Some(s) = &self.saver { return s.stale() }
        if let Some(g) = &self.gate { return !self.dirty.is_empty() || g.working() }
        !self.dirty.is_empty() || self.wins.iter().any(|w| w.motion.is_some() || (w.stale && !w.minimized) || w.app.busy())
    }

    pub fn tick(&mut self) {
        let busy: Vec<u32> = self.wins.iter().filter(|w| w.app.busy()).map(|w| w.id).collect();
        for id in busy { self.with_app(id, |a, cx| a.idle(cx)) }
        let now = Instant::now();
        if self.saver.is_none() && now - self.last_input >= Duration::from_secs(self.settings.idle as u64 * 60) && !self.gate.as_ref().is_some_and(|g| g.working()) { self.rest() }
        // Nobody can see what the programs or the clock in the bar would change.
        if let Some(s) = &mut self.saver { return s.tick(lang::now(self.settings.utc_offset)) }
        if let Some(g) = &mut self.gate { let o = g.tick(); self.gate_out(o) }
        if self.greeting.as_ref().is_some_and(|g| now >= g.1) { self.end_greeting() }
        let n = self.toasts.len();
        self.toasts.retain(|t| now < t.1);
        if n != self.toasts.len() { self.damage(self.toast_area()) }
        if now - self.last_tick >= Duration::from_secs(1) {
            self.last_tick = now;
            for w in &mut self.wins { if w.app.tick() { w.stale = true } }
            // Only while somebody is there to read it.
            if self.gate.is_none() && now - self.last_input < Duration::from_secs(60) { if let Some(n) = self.watch.as_mut().and_then(|w| w.tick()) { self.toast_for(n, Duration::from_secs(12)) } }
            if programs::scan() { self.damage(rect(0, self.h - DOCK_STRIP, self.w, DOCK_STRIP)) }
            let c = self.clock_text();
            if c != self.clock { self.clock = c; self.damage(rect(0, 0, self.w, BAR_H)) }
        }
    }

    // ---- drawing -------------------------------------------------------------------------

    fn paint_window(w: &mut Win, focused: bool) {
        let t = theme();
        let r = w.rect;
        if (w.surf.w, w.surf.h) != (r.w, r.h) { w.surf = Canvas::new(r.w, r.h) }
        let mut body = Canvas::new(r.w, r.h - TITLE_H);
        body.fill(body.bounds(), t.bg);
        w.app.draw(&mut body);
        let s = &mut w.surf;
        s.fill(rect(0, 0, r.w, TITLE_H), if focused { t.bar } else { t.panel });
        s.fill(rect(0, TITLE_H - 1, r.w, 1), t.line);
        for (i, col) in [0xfff0625a, 0xfff2b63d, 0xff4fbf5a].into_iter().enumerate() {
            s.circle(20.0 + 20.0 * i as f32, TITLE_H as f32 / 2.0, 6.0, if focused { col } else { t.line });
        }
        let title = ellipsize(Face::Bold, 13.0, &w.app.title(), r.w - 170);
        s.text_center(rect(80, 0, r.w - 160, TITLE_H), Face::Bold, 13.0, if focused { t.text } else { t.dim }, &title);
        s.blit_rounded(&body, 0, TITLE_H, 0);
        s.rrect_outline(rect(0, 0, r.w, r.h), RADIUS, 1.0, if t.dark { 0x38ffffff } else { 0x26000000 });
        w.stale = false;
    }

    /// Redraw whatever changed into `frame`; returns the part that is different.
    pub fn render(&mut self) -> Option<Rect> {
        if let Some(s) = &mut self.saver { return s.draw(&mut self.frame) }
        if let Some(g) = &mut self.gate {
            let d = std::mem::take(&mut self.dirty);
            if d.is_empty() { return None }
            self.frame.set_clip(d);
            if d.right() > Gate::panel(self.w, self.h).right() { self.frame.blit_rounded(&self.wall, 0, 0, 0) }
            g.draw(&mut self.frame, self.w, self.h);
            let b = self.frame.bounds();
            self.frame.set_clip(b);
            return Some(d);
        }
        let now = Instant::now();
        let front = self.focused();
        for i in 0..self.wins.len() {
            let w = &mut self.wins[i];
            if w.stale && (!w.minimized || w.motion.is_some()) { Self::paint_window(w, Some(i) == front); let r = w.rect; self.damage(r) }
        }
        let (bar, icons) = self.dock_layout();
        let items = self.dock_items();
        for i in 0..self.wins.len() {
            if let Some((_, t0)) = self.wins[i].motion {
                let r = Self::outer(self.wins[i].rect).union(&rect(bar.x, bar.y, bar.w, bar.h));
                self.damage(r);
                if now - t0 >= ANIM { self.wins[i].motion = None }
            }
        }
        if self.dirty.is_empty() { return None }

        // Glass reads what is under it, so a panel that is touched is redrawn as a whole.
        let mut d = self.dirty;
        let dock_zone = rect(bar.x - 40, self.h - DOCK_STRIP, bar.w + 80, DOCK_STRIP);
        let mut panels = vec![rect(0, 0, self.w, BAR_H), dock_zone];
        if let Some(m) = &self.menu { panels.push(rect(m.rect.x - 30, 0, m.rect.w + 60, m.rect.bottom() + 40)) }
        if self.launcher.is_some() { panels.push(self.launcher_area()) }
        if !self.toasts.is_empty() { panels.push(self.toast_area()) }
        if self.greeting.is_some() { panels.push(Self::outer(self.greeting_area())) }
        if self.confirm.is_some() { panels.push(self.confirm_area()) }
        loop {
            let before = d;
            for p in &panels { if !p.intersect(&d).is_empty() { d = d.union(p) } }
            if d == before { break }
        }
        let d = d.intersect(&rect(0, 0, self.w, self.h));
        self.dirty = Rect::default();

        let t = theme();
        let f = &mut self.frame;
        f.set_clip(d);
        // A full-screen window hides the wallpaper, but its corners do not: always draw it.
        f.blit_rounded(&self.wall, 0, 0, 0);
        for (i, w) in self.wins.iter().enumerate() {
            let r = w.rect;
            if let Some((m, t0)) = w.motion {
                let p = ((now - t0).as_secs_f32() / ANIM.as_secs_f32()).clamp(0.0, 1.0);
                let ease = 1.0 - (1.0 - p).powi(3);
                let icon = items.iter().position(|k| *k == w.kind).map_or(bar, |i| icons[i]);
                let small = rect(r.x + r.w / 16, r.y + r.h / 16, r.w * 7 / 8, r.h * 7 / 8);
                let (from, to, a) = match m { Motion::Open => (small, r, ease), Motion::Minimize => (r, icon, 1.0 - ease * 0.85), Motion::Restore => (icon, r, 0.15 + ease * 0.85) };
                let l = |a: i32, b: i32| a + ((b - a) as f32 * ease) as i32;
                f.blit_scaled(&w.surf, rect(l(from.x, to.x), l(from.y, to.y), l(from.w, to.w).max(1), l(from.h, to.h).max(1)), (a * 256.0) as u32);
            } else if !w.minimized && !Self::outer(r).intersect(&d).is_empty() {
                f.shadow(r, RADIUS, SHADOW, 10, if Some(i) == front { 100 } else { 55 });
                f.blit_rounded(&w.surf, r.x, r.y, RADIUS);
            }
        }
        let f = &mut self.frame;
        // Dock
        if !dock_zone.intersect(&d).is_empty() {
            f.shadow(bar, 20, 24, 4, 45);
            f.glass(bar, 20, with_alpha(t.glass, 130));
            f.rrect_outline(bar, 20, 1.0, if t.dark { 0x30ffffff } else { 0x70ffffff });
            for (k, r) in items.iter().zip(&icons) {
                f.blit(&icons::icon(*k, r.w), r.x, r.y);
                if self.wins.iter().any(|w| w.kind == *k) { f.circle(r.x as f32 + r.w as f32 / 2.0, bar.bottom() as f32 - 6.0, 2.0, t.text) }
            }
            if self.dock_hot && self.drag == Drag::None {
                if let Some(i) = icons.iter().position(|r| self.mouse.0 >= r.x && self.mouse.0 < r.right()) {
                    let n = items[i].name();
                    let w = text_width(Face::Ui, 13.0, n) + 24;
                    let r = rect(icons[i].x + icons[i].w / 2 - w / 2, icons[i].y - 38, w, 27);
                    f.glass(r, 8, t.glass);
                    f.text_center(r, Face::Ui, 13.0, t.text, n);
                }
            }
        }
        self.draw_bar();
        self.draw_launcher();
        let r = self.greeting_area();
        let f = &mut self.frame;
        if let Some((s, _)) = &self.greeting {
            f.shadow(r, 18, SHADOW, 8, 70);
            f.glass(r, 18, with_alpha(t.glass, 215));
            f.text_center(rect(r.x, r.y + 22, r.w, 62), Face::Ui, 44.0, t.accent, TABIK_PUN);
            f.text_center(rect(r.x, r.y + 96, r.w, 30), Face::Bold, 20.0, t.text, s);
        }
        for (i, (s, _)) in self.toasts.iter().enumerate() {
            let r = rect(self.w - 336, BAR_H + 12 + i as i32 * 66, 320, 56);
            f.shadow(r, 13, 20, 4, 50);
            f.glass(r, 13, with_alpha(t.glass, 215));
            siger::gold(f, r.x + 28, r.y + 37, 32, siger::STEPS);
            let (a, b) = two_lines(Face::Ui, 13.0, s, r.w - 64);
            let h = if b.is_empty() { r.h } else { 26 };
            f.text_in(rect(r.x + 52, r.y + (r.h - h) / 2 - if b.is_empty() { 0 } else { 9 }, r.w - 64, h), Face::Ui, 13.0, t.text, &a);
            if !b.is_empty() { f.text_in(rect(r.x + 52, r.y + (r.h - h) / 2 + 9, r.w - 64, h), Face::Ui, 13.0, t.text, &b) }
        }
        if let Some(p) = self.confirm {
            let (no, yes) = self.confirm_buttons();
            let r = self.confirm_rect();
            let f = &mut self.frame;
            siger::dialog(f, r);
            let (q, b) = match p { Power::Off => (tr("Matikan komputer?"), tr("Matikan")), Power::Reboot => (tr("Mulai ulang komputer?"), tr("Mulai Ulang")), Power::Logout => (tr("Keluar dari akun ini?"), tr("Keluar")) };
            f.text_center(rect(r.x + 16, r.y + siger::HEAD, r.w - 32, 24), Face::Bold, 16.0, t.text, q);
            f.text_center(rect(r.x + 16, r.y + siger::HEAD + 28, r.w - 32, 20), Face::Ui, 13.0, t.dim, tr("Program yang masih berjalan akan dihentikan."));
            button(f, no, tr("Batal"), false);
            button(f, yes, b, true);
        }
        let b = self.frame.bounds();
        self.frame.set_clip(b);
        Some(d)
    }

    fn draw_bar(&mut self) {
        let t = theme();
        let (titles, menus, open) = (self.menu_titles(), self.menus(), self.menu.as_ref().filter(|m| !m.popup).map(|m| m.index));
        let f = &mut self.frame;
        f.glass(rect(0, 0, self.w, BAR_H), 0, t.glass);
        for (i, r) in titles.iter().enumerate() {
            if open == Some(i) { f.rrect(rect(r.x, 3, r.w, BAR_H - 6), 5, if t.dark { 0x30ffffff } else { 0x1c000000 }) }
            if i == 0 { siger::plain(f, r.x + 17, BAR_H / 2, 24, t.text) }
            else { f.text_center(*r, if i == 1 { Face::Bold } else { Face::Ui }, 13.0, t.text, &menus[i].0) }
        }
        let w = text_width(Face::Ui, 13.0, &self.clock);
        f.text_in(rect(self.w - w - 16, 0, w + 4, BAR_H), Face::Ui, 13.0, t.text, &self.clock);
        let Some(m) = &self.menu else { return };
        f.shadow(m.rect, 9, 26, 6, 70);
        f.glass(m.rect, 9, with_alpha(t.glass, 225));
        f.rrect_outline(m.rect, 9, 1.0, t.line);
        let mut y = m.rect.y + 6;
        for (i, it) in menus[m.index].1.iter().enumerate() {
            let h = Self::item_h(it);
            let r = rect(m.rect.x + 6, y, m.rect.w - 12, h);
            y += h;
            if it.label == "-" { f.fill(rect(r.x + 8, r.y + h / 2, r.w - 16, 1), t.line); continue }
            let on = m.hover == Some(i);
            if on { f.rrect(r, 5, t.accent) }
            f.text_in(rect(r.x + 12, r.y, r.w - 12, h), Face::Ui, 13.0, if on { 0xffffffff } else { t.text }, &it.label);
            if let Some(k) = it.key {
                let s = if k == ' ' { format!("⌘ {}", tr("Spasi")) } else { format!("⌘ {}", k.to_ascii_uppercase()) };
                let w = text_width(Face::Ui, 13.0, &s);
                f.text_in(rect(r.right() - w - 10, r.y, w + 4, h), Face::Ui, 13.0, if on { 0xffffffff } else { t.dim }, &s);
            }
        }
    }

    fn draw_launcher(&mut self) {
        let Some(l) = &self.launcher else { return };
        let t = theme();
        let r = self.launcher_rect(l.hits.len());
        let f = &mut self.frame;
        f.shadow(r, 16, SHADOW, 12, 100);
        f.glass(r, 16, with_alpha(t.glass, 215));
        f.rrect_outline(r, 16, 1.0, t.line);
        let (cx, cy) = (r.x as f32 + 28.0, r.y as f32 + 26.0);
        f.circle(cx, cy, 8.0, t.dim);
        f.circle(cx, cy, 6.0, t.panel);
        f.line(cx + 6.0, cy + 6.0, cx + 11.0, cy + 11.0, 2.4, t.dim);
        let q = rect(r.x + 52, r.y, r.w - 70, 56);
        if l.query.is_empty() { f.text_in(q, Face::Ui, 20.0, t.dim, tr("Cari program, berkas, atau hitung")) } else { f.text_in(q, Face::Ui, 20.0, t.text, &l.query) }
        let cw = if l.query.is_empty() { 0 } else { text_width(Face::Ui, 20.0, &l.query).min(q.w) };
        f.fill(rect(q.x + cw + 1, q.y + 16, 2, 24), t.accent);
        if !l.hits.is_empty() { f.fill(rect(r.x, r.y + 56, r.w, 1), t.line) }
        for (i, h) in l.hits.iter().enumerate() {
            let row = rect(r.x + 8, r.y + 62 + i as i32 * 40, r.w - 16, 38);
            let on = i == l.sel;
            if on { f.rrect(row, 8, t.accent) }
            let (fg, dim) = if on { (0xffffffff, 0xd0ffffff) } else { (t.text, t.dim) };
            let label = rect(row.x + 48, row.y, row.w / 2 - 20, row.h);
            let note = rect(row.x + row.w / 2 + 36, row.y, row.w / 2 - 46, row.h);
            match h {
                Hit::App(k) => { f.blit(&icons::icon(*k, 28), row.x + 10, row.y + 5); f.text_in(label, Face::Ui, 14.0, fg, k.name()); f.text_in(note, Face::Ui, 12.0, dim, tr("Program")) }
                Hit::File(p) => {
                    if p.is_dir() { icons::folder(f, row.x + 12, row.y + 7, 24) } else { icons::file(f, row.x + 12, row.y + 7, 24) }
                    f.text_in(label, Face::Ui, 14.0, fg, &p.file_name().unwrap_or_default().to_string_lossy());
                    f.text_in(note, Face::Ui, 12.0, dim, &p.parent().unwrap_or(p).to_string_lossy());
                }
                Hit::Sum(s) => { f.blit(&icons::icon(AppKind::Calc, 28), row.x + 10, row.y + 5); f.text_in(label, Face::Bold, 14.0, fg, &format!("= {s}")); f.text_in(note, Face::Ui, 12.0, dim, tr("Enter untuk menyalin")) }
            }
        }
    }
}

impl Desktop {
    /// Repaint everything on the next `render`.
    pub fn redraw_all(&mut self) { self.focus_changed(); self.damage_all() }
    /// For tests: what the user would see or do by other means.
    pub fn front_title(&self) -> Option<String> { self.focused().map(|i| self.wins[i].app.title()) }
    pub fn clipboard(&self) -> &str { &self.clipboard }
    pub fn greeting(&self) -> Option<&str> { self.greeting.as_ref().map(|g| g.0.as_str()) }
    pub fn notices(&self) -> Vec<&str> { self.toasts.iter().map(|t| t.0.as_str()).collect() }
    pub fn change_settings(&mut self, s: Settings) { self.settings = s; self.apply_settings() }
    /// Top-left corner of the front window.
    pub fn front_origin(&self) -> Option<(i32, i32)> { self.focused().map(|i| (self.wins[i].rect.x, self.wins[i].rect.y)) }
    pub fn front_rect(&self) -> Option<Rect> { self.focused().map(|i| self.wins[i].rect) }
}
