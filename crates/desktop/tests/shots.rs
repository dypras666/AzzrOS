// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! Drives the desktop without a screen; set SHOTS=dir to keep pictures of it.
use desktop::{app::*, wm::*};
use std::time::{Duration, Instant};

mod common;
use common::*;

#[test]
fn a_session() {
    let home = std::env::temp_dir().join(format!("amr-home-{}", std::process::id()));
    std::fs::create_dir_all(home.join("Dokumen")).unwrap();
    std::fs::create_dir_all(home.join("Unduhan")).unwrap();
    std::fs::write(home.join("Dokumen/catatan.txt"), "Belanja\n- kopi\n- beras").unwrap();
    std::fs::write(home.join("baca-saya.txt"), "halo").unwrap();
    std::env::set_var("HOME", &home);

    let mut d = Desktop::new(1280, 800, Settings::default());
    settle(&mut d);
    shot(&d.frame, "1-desktop");

    d.open(AppKind::Files, None);
    settle(&mut d);
    d.open(AppKind::Terminal, None);
    settle(&mut d);
    keys(&mut d, "echo halo dunia\n");
    settle(&mut d);
    d.pointer(640, 760);
    settle(&mut d);
    shot(&d.frame, "2-windows");
    assert_damage_is_complete(&mut d, "windows");
    d.pointer(400, 300);
    settle(&mut d);
    assert_damage_is_complete(&mut d, "dock left");

    // Type into a new document, try to close it, save it under a name.
    d.open(AppKind::Editor, None);
    settle(&mut d);
    keys(&mut d, "Halo dari editor\nbaris dua");
    cmd(&mut d, Key::Char('w'));
    settle(&mut d);
    shot(&d.frame, "3-editor-close");
    d.key(Key::Enter);
    d.key(Key::Enter);
    settle(&mut d);
    assert_eq!(std::fs::read_to_string(home.join("Dokumen/Tanpa Judul.txt")).unwrap(), "Halo dari editor\nbaris dua");

    cmd(&mut d, Key::Char(' '));
    keys(&mut d, "ca");
    settle(&mut d);
    shot(&d.frame, "4-launcher");
    d.key(Key::Esc);
    settle(&mut d);
    assert_damage_is_complete(&mut d, "launcher closed");

    click(&mut d, 27, 10);
    d.pointer(60, 70);
    settle(&mut d);
    shot(&d.frame, "5-menu");
    d.key(Key::Esc);

    // The last entry asks first, in a dialog. Its buttons are 52 above its lower edge.
    click(&mut d, 27, 10);
    click(&mut d, 60, 160);
    settle(&mut d);
    shot(&d.frame, "5-power");
    assert_damage_is_complete(&mut d, "power dialog");
    let asking = d.frame.px.clone();
    click(&mut d, 640 - 190 + 24 + 80, 315 + 176 - 36);
    settle(&mut d);
    assert!(d.frame.px != asking, "the dialog is gone");
    assert_damage_is_complete(&mut d, "power dialog closed");

    d.open(AppKind::Calc, None);
    keys(&mut d, "12*(3+4)\n");
    d.open(AppKind::Monitor, None);
    d.open(AppKind::Settings, None);
    settle(&mut d);
    // The settings window is centred in front: choose "Gelap".
    let (x, y) = d.front_origin().unwrap();
    click(&mut d, x + 176 + 28 + 200, y + 38 + 90);
    d.open(AppKind::About, None);
    settle(&mut d);
    shot(&d.frame, "6-dark");
    assert_damage_is_complete(&mut d, "dark");
    assert!(Settings::load().dark, "the choice is kept");

    // Slide windows about, tile, minimise, and check nothing is left behind.
    let (x, y) = d.front_origin().unwrap();
    d.pointer(x + 200, y + 12);
    d.button(true, false);
    for i in 0..40 { d.pointer(x + 200 + i * 9, y + 12 + i * 3); d.render(); }
    d.button(false, false);
    settle(&mut d);
    assert_damage_is_complete(&mut d, "moved");
    cmd(&mut d, Key::Char('m'));
    settle(&mut d);
    assert_damage_is_complete(&mut d, "minimised");
    for _ in 0..12 { cmd(&mut d, Key::Char('q')) }
    settle(&mut d);
    assert_damage_is_complete(&mut d, "all closed");
    std::fs::remove_dir_all(home).unwrap();
}

/// Cut and paste with the right button and with Ctrl, and the calculator's amounts in rupiah.
#[test]
fn files_move_and_rupiah() {
    let dir = std::env::temp_dir().join(format!("sigeros-move-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("a")).unwrap();
    std::fs::create_dir_all(dir.join("b")).unwrap();
    std::fs::write(dir.join("a/x.txt"), "hi").unwrap();
    let mut d = Desktop::new(1280, 800, Settings::default());
    d.save_settings = false;
    let ctrl = |d: &mut Desktop, c| { d.set_mods(Mods { ctrl: true, ..Default::default() }); d.key(Key::Char(c)); d.set_mods(Mods::default()) };
    // Windows look at their folder once a second, so wait for that too.
    let done = |d: &mut Desktop, p: &std::path::Path| {
        let end = Instant::now() + Duration::from_secs(10);
        while !p.exists() && Instant::now() < end { settle(d) }
        assert!(p.exists(), "{p:?}");
        std::thread::sleep(Duration::from_millis(1100));
        settle(d);
    };

    d.open(AppKind::Files, Some(dir.join("a")));
    settle(&mut d);
    let (x, y) = d.front_origin().unwrap();
    // The first file: right of the side bar, below the title and the tool bar.
    d.pointer(x + 168 + 60, y + 38 + 44 + 40);
    d.button(true, true);
    d.button(false, true);
    settle(&mut d);
    shot(&d.frame, "files-context");
    assert_damage_is_complete(&mut d, "context menu");
    // Open, New Folder, Rename, a line, Cut.
    click(&mut d, x + 168 + 60 + 40, y + 38 + 44 + 40 + 6 + 3 * 25 + 11 + 12);
    settle(&mut d);
    assert_damage_is_complete(&mut d, "context menu closed");
    d.open(AppKind::Files, Some(dir.join("b")));
    ctrl(&mut d, 'v');
    done(&mut d, &dir.join("b/x.txt"));
    assert!(!dir.join("a/x.txt").exists(), "it was moved");
    settle(&mut d);
    d.key(Key::Char('x'));
    ctrl(&mut d, 'c');
    ctrl(&mut d, 'v');
    done(&mut d, &dir.join("b/x 2.txt"));
    assert!(dir.join("b/x.txt").exists(), "it was copied");

    // In the corner there is no room to the right of the pointer, nor below it.
    cmd(&mut d, Key::Char('q'));
    d.open(AppKind::Files, Some(dir.join("b")));
    let (x, y) = d.front_origin().unwrap();
    click(&mut d, x + 60, y + 19);
    d.pointer(1270, 700);
    d.button(true, true);
    d.button(false, true);
    settle(&mut d);
    shot(&d.frame, "files-context-corner");
    assert_damage_is_complete(&mut d, "context menu in the corner");
    d.key(Key::Esc);

    d.open(AppKind::Calc, None);
    keys(&mut d, "1.500.000*2");
    settle(&mut d);
    shot(&d.frame, "calc-typing");
    d.key(Key::Enter);
    settle(&mut d);
    shot(&d.frame, "calc-rupiah");
    let (x, y) = d.front_origin().unwrap();
    click(&mut d, x + 30, y + 38 + 22);
    settle(&mut d);
    shot(&d.frame, "calc-plain");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn screen_changes_size() {
    let mut d = Desktop::new(1280, 800, Settings::default());
    d.save_settings = false;
    d.open(AppKind::Calc, None);
    d.open(AppKind::About, None);
    settle(&mut d);
    let (x, y) = d.front_origin().unwrap();
    let green = |d: &mut Desktop, x, y| click(d, x + 60, y + 19);
    green(&mut d, x, y);
    settle(&mut d);
    assert_eq!(d.front_rect().unwrap(), desktop::gfx::rect(0, BAR_H, 1280, 800 - BAR_H));
    for (w, h) in [(1728, 1116), (800, 600), (1470, 956)] {
        d.resize(w, h);
        settle(&mut d);
        assert_eq!((d.frame.w, d.frame.h), (w, h));
        assert_eq!(d.front_rect().unwrap(), desktop::gfx::rect(0, BAR_H, w, h - BAR_H), "a zoomed window follows the screen");
        assert_damage_is_complete(&mut d, "resized");
    }
    shot(&d.frame, "7-resized");
    // A zoomed window can be made smaller from its edge.
    d.pointer(1470 - 7, 400);
    d.button(true, false);
    d.pointer(1000, 400);
    d.button(false, false);
    settle(&mut d);
    assert_eq!(d.front_rect().unwrap().w, 1470 - 463);
    assert_damage_is_complete(&mut d, "zoomed window resized");
    // Windows that would be off a smaller screen are brought back.
    d.resize(640, 480);
    settle(&mut d);
    let r = d.front_rect().unwrap();
    assert!(r.x >= 0 && r.right() <= 640 && r.bottom() <= 480);
}

/// Every program in every language; in a debug build this also fails if a button is too small for its text.
#[test]
fn all_languages() {
    std::env::set_var("AMR_UPDATE", concat!(env!("CARGO_MANIFEST_DIR"), "/tests/update.sh"));
    // Theme, language and fonts belong to a thread, so the languages can take their turns at the same time.
    std::thread::scope(|t| for (i, (code, _)) in desktop::lang::LANGS.iter().enumerate() { t.spawn(move || {
        let mut d = Desktop::new(1280, 800, Settings { lang: i, ..Default::default() });
        d.save_settings = false;
        for k in [AppKind::Files, AppKind::Editor, AppKind::Monitor, AppKind::Calc, AppKind::About] {
            d.open(k, None);
            if k == AppKind::Files { cmd(&mut d, Key::Char('d')) }
            if k == AppKind::Editor { keys(&mut d, "x"); cmd(&mut d, Key::Char('w')) }
            settle(&mut d);
        }
        shot(&d.frame, &format!("lang-{code}-programs"));
        d.open(AppKind::Settings, None);
        let (x, y) = d.front_origin().unwrap();
        for page in 0..5 { click(&mut d, x + 60, y + 38 + 24 + page * 34); settle(&mut d) }
        shot(&d.frame, &format!("lang-{code}-language"));
        click(&mut d, x + 60, y + 38 + 24 + 5 * 34);
        std::thread::sleep(Duration::from_millis(900));
        settle(&mut d);
        for _ in 0..4 { settle(&mut d) }
        shot(&d.frame, &format!("lang-{code}-updates"));
        click(&mut d, x + 60, y + 38 + 24 + 7 * 34);
        settle(&mut d);
        shot(&d.frame, &format!("lang-{code}-lock"));
        click(&mut d, 80, 10);
        settle(&mut d);
        d.key(Key::Esc);
        cmd(&mut d, Key::Char(' '));
        settle(&mut d);
        shot(&d.frame, &format!("lang-{code}-search"));
        d.key(Key::Esc);
        settle(&mut d);
        assert_damage_is_complete(&mut d, code);
    }); });
}

#[test]
fn frame_time() {
    let mut d = Desktop::new(1920, 1080, Settings::default());
    d.open(AppKind::Files, None);
    d.open(AppKind::About, None);
    settle(&mut d);
    let t = Instant::now();
    for _ in 0..60 { d.redraw_all(); d.render(); }
    println!("full 1080p frame: {:?}", t.elapsed() / 60);
    let (x, y) = d.front_origin().unwrap();
    d.pointer(x + 200, y + 12);
    d.button(true, false);
    let t = Instant::now();
    for i in 0..60 { d.pointer(x + 200 + i, y + 12); d.render(); }
    println!("moving a window: {:?}", t.elapsed() / 60);
}

/// Accounts without a system behind them. `enter` does nothing, so the test stays whoever it is.
struct Fake { users: std::sync::Mutex<Vec<accounts::User>>, made: std::sync::Mutex<Option<desktop::gate::New>>, auto: Option<String> }
impl Fake {
    fn with(names: &[(&str, &str)]) -> std::sync::Arc<Fake> {
        let u = names.iter().enumerate().map(|(i, (n, f))| accounts::User { name: n.to_string(), uid: 1000 + i as u32, gid: 1000 + i as u32, full: f.to_string(), home: format!("/home/{n}").into(), shell: "/bin/sh".into() }).collect();
        std::sync::Arc::new(Fake { users: std::sync::Mutex::new(u), made: Default::default(), auto: None })
    }
}
impl desktop::gate::System for Fake {
    fn users(&self) -> Vec<accounts::User> { self.users.lock().unwrap().clone() }
    fn host(&self) -> String { "sigeros".into() }
    fn defaults(&self) -> Settings { Settings::default() }
    fn autologin(&self) -> Option<String> { self.auto.clone() }
    fn check(&self, u: &str, p: &str) -> Result<(), accounts::Error> { if p == "rahasia" && u == self.users.lock().unwrap().last().unwrap().name { Ok(()) } else { Err(accounts::Error::WrongPassword) } }
    fn create(&self, n: &desktop::gate::New) -> Result<(), accounts::Error> { *self.made.lock().unwrap() = Some(n.clone()); Ok(()) }
    fn enter(&self, _: &str) -> Result<(), accounts::Error> { Ok(()) }
}

/// The wizard with the keyboard alone, from the first page to the desktop.
#[test]
fn wizard() {
    let sys = Fake::with(&[]);
    let mut d = Desktop::new(1280, 800, Settings::default());
    d.save_settings = false;
    d.start(sys.clone());
    settle(&mut d);
    shot(&d.frame, "wizard-1-language");
    d.key(Key::Down); // English
    d.key(Key::Up);
    d.key(Key::Enter);
    keys(&mut d, " Dapur\n"); // a space becomes a dash, capitals become small
    settle(&mut d);
    shot(&d.frame, "wizard-2-computer");
    assert!(sys.made.lock().unwrap().is_none());
    keys(&mut d, "Budi Santoso\n\nrahasia\nrahasiX\n");
    settle(&mut d);
    shot(&d.frame, "wizard-3-account");
    keys(&mut d, "rahasia\n"); // the wrong repetition was cleared and has the focus
    settle(&mut d);
    d.key(Key::Right); // dark
    settle(&mut d);
    shot(&d.frame, "wizard-4-look");
    assert_damage_is_complete(&mut d, "wizard");
    d.key(Key::Enter);
    settle(&mut d);
    settle(&mut d);
    let n = sys.made.lock().unwrap().clone().expect("an account was made");
    assert_eq!((n.host.as_str(), n.full.as_str(), n.user.as_str(), n.password.as_str(), n.autologin, n.settings.dark), ("sigeros-dapur", "Budi Santoso", "budi", "rahasia", false, true));
    assert_eq!(d.greeting(), Some("Tabik Pun, budi"));
    shot(&d.frame, "wizard-5-desktop");
    assert_damage_is_complete(&mut d, "after the wizard");
}

#[test]
fn login_and_lock() {
    let sys = Fake::with(&[("budi", "Budi Santoso"), ("sari", "Sari Dewi"), ("tamu", "")]);
    let mut d = Desktop::new(1280, 800, Settings::default());
    d.save_settings = false;
    d.start(sys);
    d.key(Key::Up); // the last of the three
    keys(&mut d, "salah\n");
    settle(&mut d);
    assert!(d.greeting().is_none());
    shot(&d.frame, "login-wrong");
    cmd(&mut d, Key::Char(' '));
    d.open(AppKind::Calc, None);
    settle(&mut d);
    assert!(d.front_rect().is_some());
    keys(&mut d, "rahasia\n");
    settle(&mut d);
    shot(&d.frame, "login-done");
    // Locked: nothing of the desktop is left on the screen, and no key gets through to it.
    cmd(&mut d, Key::Char('l'));
    settle(&mut d);
    let locked = d.frame.px.clone();
    assert!(d.greeting().is_none());
    shot(&d.frame, "lock");
    for k in [Key::Esc, Key::Tab, Key::Enter] { d.key(k) }
    cmd(&mut d, Key::Char('q'));
    click(&mut d, 27, 10);
    click(&mut d, 640, 755);
    settle(&mut d);
    assert!(locked[..1280 * 28].iter().zip(&d.frame.px).filter(|(a, b)| a != b).count() == 0, "no menu bar");
    keys(&mut d, "rahasia\n");
    settle(&mut d);
    assert!(d.front_rect().is_some(), "the calculator is still open");
    assert!(d.greeting().is_none(), "only who logs in is greeted, not who comes back");
    assert_damage_is_complete(&mut d, "unlocked");
}

/// Who starts the computer is greeted, also when no password is asked for.
#[test]
fn tabik_pun() {
    let fake = Fake::with(&[("budi", "Budi Santoso")]);
    let mut d = Desktop::new(1280, 800, Settings::default());
    d.save_settings = false;
    d.start(std::sync::Arc::new(Fake { users: std::sync::Mutex::new(fake.users.lock().unwrap().clone()), made: Default::default(), auto: Some("budi".into()) }));
    settle(&mut d);
    assert_eq!((d.locked(), d.greeting()), (false, Some("Tabik Pun, Budi Santoso")));
    shot(&d.frame, "tabik-pun");
    assert_damage_is_complete(&mut d, "the greeting");
    // It goes away by itself, and leaves nothing behind.
    std::thread::sleep(Duration::from_millis(3600));
    d.tick();
    assert!(d.greeting().is_none());
    settle(&mut d);
    assert_damage_is_complete(&mut d, "after the greeting");
    // Or as soon as there is something to do.
    for click_it in [false, true] {
        d.start(fake.clone());
        settle(&mut d);
        shot(&d.frame, "tabik-pun-login");
        keys(&mut d, "rahasia\n");
        settle(&mut d);
        assert!(d.greeting().is_some() && !d.locked());
        if click_it { click(&mut d, 640, 300) } else { d.key(Key::Esc) }
        assert!(d.greeting().is_none());
        settle(&mut d);
        assert_damage_is_complete(&mut d, "a greeting that was ended");
    }
}

/// Nobody touches the computer for a while.
#[test]
fn left_alone() {
    let minutes = |d: &mut Desktop, n: u64| { d.last_input = Instant::now() - Duration::from_secs(n * 60); d.tick() };
    let start = |settings: Settings| {
        let mut d = Desktop::new(1280, 800, settings);
        d.save_settings = false;
        d.start(Fake::with(&[("budi", "Budi Santoso")]));
        d
    };
    let lit = |d: &Desktop| d.frame.px.iter().filter(|p| **p & 0xffffff != 0).count();

    // The clock comes up on the login screen too, and the key that ends it is not typed.
    let mut d = start(Settings { idle: 5, ..Default::default() });
    settle(&mut d);
    let login = d.frame.px.clone();
    minutes(&mut d, 4);
    assert!(!d.resting() && d.wait() > 0);
    minutes(&mut d, 5);
    assert!(d.resting() && d.busy());
    assert_eq!(d.render(), Some(d.frame.bounds()));
    assert!(!d.busy() && d.render().is_none(), "painted once, then it sleeps");
    assert!((100..20_000).contains(&lit(&d)), "a clock on black");
    shot(&d.frame, "rest-clock");
    d.key(Key::Char('x'));
    settle(&mut d);
    assert!(!d.resting());
    assert_eq!(login.iter().zip(&d.frame.px).skip(1280 * 250).filter(|(a, b)| a != b).count(), 0, "nothing was typed into the password");

    // With a user logged in. Going through the login screen would load the settings of whoever runs this test.
    for (autolock, saver) in [(true, "clock"), (false, "clock"), (true, "off"), (false, "off"), (true, "none"), (false, "none")] {
        let s = Settings::parse(&format!("idle_minutes=1\nautolock={}\nscreensaver={saver}\n", autolock as i32));
        assert_eq!(Settings::parse(&s.serialize()), s);
        let mut d = Desktop::new(1280, 800, s);
        d.save_settings = false;
        d.use_accounts(Fake::with(&[("budi", "Budi Santoso")]), "budi");
        d.open(AppKind::Calc, None);
        keys(&mut d, "12");
        settle(&mut d);
        click(&mut d, 27, 10); // a menu is open
        settle(&mut d);
        minutes(&mut d, 1);
        let what = format!("lock {autolock}, saver {saver}");
        assert_eq!((d.resting(), d.screen_off()), (saver != "none", saver == "off"), "{what}");
        d.render();
        if saver == "off" { assert_eq!((lit(&d), d.wait()), (0, -1), "{what}") }
        if saver != "none" { d.button(true, false); d.button(false, false) }
        settle(&mut d);
        assert!(!d.resting());
        assert_damage_is_complete(&mut d, &what);
        // Only a locked screen has no menu bar: its clock is somewhere else and the wallpaper reaches the top.
        assert_eq!(d.locked(), autolock, "{what}");
        shot(&d.frame, &format!("rest-{saver}-{}", if autolock { "locked" } else { "open" }));
        if autolock { keys(&mut d, "rahasia\n"); settle(&mut d); assert!(!d.locked(), "{what}") }
        assert!(d.front_rect().is_some());
    }

    // Chosen in the settings: 5 minutes instead of 10, a dark screen, no lock.
    let mut d = Desktop::new(1280, 800, Settings::default());
    d.save_settings = false;
    d.use_accounts(Fake::with(&[("budi", "Budi Santoso")]), "budi");
    d.open(AppKind::Settings, None);
    let (x, y) = d.front_origin().unwrap();
    for (px, py) in [(60, 24 + 7 * 34), (224, 108), (408, 190), (214, 246)] { click(&mut d, x + px, y + 38 + py); settle(&mut d) }
    shot(&d.frame, "rest-settings");
    minutes(&mut d, 4);
    assert!(!d.resting());
    minutes(&mut d, 5);
    assert_eq!((d.resting(), d.screen_off(), d.locked()), (true, true, false));

    // Programs that go on writing do not keep the computer busy.
    let mut d = Desktop::new(1280, 800, Settings { idle: 1, ..Default::default() });
    d.save_settings = false;
    d.open(AppKind::Monitor, None);
    settle(&mut d);
    minutes(&mut d, 1);
    d.render();
    d.redraw_all();
    d.toast("x");
    d.tick();
    assert!(!d.busy());
    // Another size of screen, meanwhile.
    d.resize(800, 600);
    d.tick();
    d.render();
    assert!((100..20_000).contains(&lit(&d)));
    d.set_mods(Mods { shift: true, ..Default::default() });
    assert!(!d.resting(), "Shift alone is enough");
    settle(&mut d);
    assert_damage_is_complete(&mut d, "back from another size");
}

/// Every page in every language and on small screens. The buttons check in a debug build that their text fits.
#[test]
fn gate_everywhere() {
    for (i, (code, _)) in desktop::lang::LANGS.iter().enumerate() {
        for (w, h) in [(1280, 800), (800, 480)] {
            let mut d = Desktop::new(w, h, Settings { lang: i, ..Default::default() });
            d.save_settings = false;
            d.start(Fake::with(&[]));
            for (page, s) in ["\n", "\n", "Budi\n\nrahasia\nrahasia\n", ""].iter().enumerate() {
                d.tick(); d.render();
                shot(&d.frame, &format!("gate-{code}-{w}-{page}"));
                keys(&mut d, s);
            }
            let mut d = Desktop::new(w, h, Settings { lang: i, dark: true, ..Default::default() });
            d.start(Fake::with(&[("budi", "Budi Santoso"), ("sari", "Sari Dewi")]));
            d.render();
            shot(&d.frame, &format!("gate-{code}-{w}-login"));
        }
    }
}

/// The account page: which commands it runs, and what they get to read. Every form is painted in every language.
#[test]
fn managing_accounts() {
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!("sigeros-users-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("bin")).unwrap();
    let store = accounts::Store { etc: dir.join("etc"), keep: None };
    store.restore().unwrap();
    store.add("budi", "Budi Santoso", "rahasia", true, true).unwrap();
    store.add("sari", "Sari Dewi", "kopi-susu", false, false).unwrap();
    for tool in ["sudo", "passwd"] {
        let (f, log) = (dir.join("bin").join(tool), dir.join("log"));
        std::fs::write(&f, format!("#!/bin/sh\nread p\nread n\necho \"{tool} $*|$p|$n\" >> {}\n[ \"$p\" = rahasia ] || {{ echo '{tool}: wrong password' >&2; exit 1; }}\n", log.display())).unwrap();
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    std::thread::scope(|t| for (i, (code, _)) in desktop::lang::LANGS.iter().enumerate() {
        let dir = &dir;
        t.spawn(move || {
            desktop::apps::users::pretend(dir.join("etc"), dir.join("bin"), 1000);
            let mut d = Desktop::new(1280, 800, Settings { lang: i, dark: i % 2 == 1, ..Default::default() });
            d.save_settings = false;
            d.open(AppKind::Settings, None);
            let (x, y) = d.front_origin().unwrap();
            let at = |d: &mut Desktop, px: i32, py: i32| click(d, x + 204 + px, y + 38 + py);
            click(&mut d, x + 60, y + 38 + 24 + 6 * 34);
            settle(&mut d);
            shot(&d.frame, &format!("users-{code}-list"));
            at(&mut d, 20, 64 + 88 + 12 + 16); // new account
            keys(&mut d, "Tono Wijaya\n\nabc\n");
            settle(&mut d);
            shot(&d.frame, &format!("users-{code}-add"));
            d.key(Key::Esc);
            at(&mut d, 20, 64 + 44 + 20); // Sari
            for (n, dy) in [(0, 50), (1, 80)] { // administrator, automatic login; French needs a second row of buttons
                at(&mut d, 8, 64 + 88 + 12 + dy + if code == &"fr" { 42 } else { 0 } + 8);
                settle(&mut d);
                shot(&d.frame, &format!("users-{code}-ask{n}"));
                d.key(Key::Esc);
            }
            if i != 0 { return }
            let answer = |d: &mut Desktop| { std::thread::sleep(Duration::from_millis(1100)); settle(d) };
            at(&mut d, 20, 64 + 88 + 12 + 16);
            keys(&mut d, "Tono Wijaya\n\nteh manis\nteh manis\nsalah\n");
            answer(&mut d);
            shot(&d.frame, "users-wrong");
            keys(&mut d, "rahasia\n");
            answer(&mut d);
            at(&mut d, 8, 64 + 88 + 12 + 58);
            keys(&mut d, "rahasia\n");
            answer(&mut d);
            assert_damage_is_complete(&mut d, "accounts");
        });
    });
    assert_eq!(std::fs::read_to_string(dir.join("log")).unwrap().lines().collect::<Vec<_>>(), [
        "sudo -S useradd -P -c Tono Wijaya tono|salah|teh manis", "sudo -S useradd -P -c Tono Wijaya tono|rahasia|teh manis", "sudo -S usermod -aG sudo sari|rahasia|"]);
    std::fs::remove_dir_all(dir).unwrap();
}
