// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! Windows of other processes: this test program starts itself once more as the program behind the window.
use desktop::{app::*, gfx::*, wm::Desktop};
use kit::{client::{self, Program}, proto::{self, FromProgram, Message}};
use std::{io::Write, mem::ManuallyDrop, os::{fd::FromRawFd, unix::net::UnixStream}};
use std::time::{Duration, Instant};

struct Demo { log: String, mark: (i32, i32), w: i32, h: i32, dirty: bool, slow: bool, desktop: ManuallyDrop<UnixStream> }
impl Program for Demo {
    fn title(&self) -> String { format!("Demo {}", self.log) }
    fn draw(&mut self, c: &mut Canvas) {
        c.fill(c.bounds(), if theme().dark { 0xff000040 } else { 0xff00ff00 });
        c.fill(rect(self.w - 10, self.h - 10, 10, 10), 0xffff0000);
        c.fill(rect(self.mark.0, self.mark.1, 4, 4), 0xff0000ff);
    }
    fn event(&mut self, e: Event, cx: &mut client::Cx) -> bool {
        match e {
            Event::Down { x, y, .. } => { self.mark = (x, y); true }
            Event::Key { key: Key::Char(c), .. } => {
                match c {
                    'x' => std::process::abort(),
                    'd' => self.dirty = true,
                    'c' => cx.copy("from the program"),
                    'v' => self.log = cx.clipboard().into(),
                    'w' => self.slow = true,
                    'h' => std::thread::sleep(Duration::from_secs(60)),
                    'q' => cx.close(),
                    // Claims to have drawn where there is no window.
                    'f' => {
                        for (x, y, dw, dh) in [(i32::MAX, 0, 100, 100), (0, i32::MAX, 100, 100), (i32::MIN, i32::MIN, i32::MAX, i32::MAX), (-1, -1, i32::MIN, i32::MIN)] {
                            self.desktop.write_all(&FromProgram::Frame { w: self.w, h: self.h, x, y, dw, dh }.write()).unwrap();
                        }
                        self.log.push('f');
                    }
                    's' => cx.resize(500, 300),
                    'o' => cx.open(&std::env::temp_dir()),
                    c => self.log.push(c),
                }
                true
            }
            Event::KeyUp { key: Key::Char(c), .. } => { self.log += &format!("^{c}"); true }
            _ => false,
        }
    }
    fn menus(&self) -> Vec<client::Menu> { vec![("Demo", vec![item("Add", Some('k'), 7)])] }
    fn command(&mut self, n: u32, _: &mut client::Cx) -> bool { self.log += &format!("[{n}]"); true }
    fn resized(&mut self, w: i32, h: i32) { (self.w, self.h) = (w, h) }
    fn unsaved(&self) -> bool { self.dirty }
    fn may_close(&mut self, _: &mut client::Cx) -> bool { self.log.push('?'); false }
    fn has_work(&self) -> bool { self.slow }
    fn work(&mut self, _: &mut client::Cx) -> bool { self.slow = false; self.log += "worked"; true }
}

#[test] #[ignore] fn child() {
    let socket = std::env::var(proto::ENV).unwrap().split(',').next().unwrap().parse().unwrap();
    let desktop = ManuallyDrop::new(unsafe { UnixStream::from_raw_fd(socket) });
    std::process::exit(client::run(|_| Demo { log: std::env::args().next_back().filter(|a| a.ends_with(".demo")).unwrap_or_default(), mark: (-9, -9), w: 0, h: 0, dirty: false, slow: false, desktop }))
}

fn until(d: &mut Desktop, what: &str, mut f: impl FnMut(&mut Desktop) -> bool) {
    let end = Instant::now() + Duration::from_secs(5);
    loop {
        for (id, _) in d.fds() { d.readable(id) }
        d.tick();
        d.render();
        if f(d) { return }
        assert!(Instant::now() < end, "{what} did not happen; the front window is {:?}", d.front_title());
        std::thread::sleep(Duration::from_millis(2));
    }
}
fn title(d: &mut Desktop, want: &str) { until(d, want, |d| d.front_title().as_deref() == Some(want)) }
fn keys(d: &mut Desktop, s: &str) { for c in s.chars() { d.key(Key::Char(c)) } }
/// The colour of the front window's contents at a place in them.
fn at(d: &Desktop, x: i32, y: i32) -> u32 { let r = d.front_rect().unwrap(); d.frame.px[((r.y + 38 + y) * d.w + r.x + x) as usize] & 0xffffff }

#[test] fn a_program_in_a_window() {
    let root = std::env::temp_dir().join(format!("sigeros-remote-{}", std::process::id()));
    let apps = root.join("usr/share/applications");
    std::fs::create_dir_all(&apps).unwrap();
    std::env::set_var("HOME", &root);
    let exe = std::env::current_exe().unwrap();
    std::env::set_var("AZZROS_ROOT", &root);
    std::os::unix::fs::symlink(&exe, root.join("usr/demo")).unwrap();
    std::fs::write(apps.join("demo.desktop"), "[Desktop Entry]\nType=Application\nName=Demo\nExec=/usr/demo --ignored --exact child --nocapture %f\nX-AzzrOS-Size=400x300\nX-AzzrOS-Extensions=demo;\n").unwrap();

    let mut d = Desktop::new(1000, 700, Settings::default());
    d.save_settings = false;
    let kind = AppKind::all().into_iter().find(|k| k.name() == "Demo").expect("the program is listed");
    d.open(kind, None);
    title(&mut d, "Demo ");
    until(&mut d, "the opening animation", |d| !d.busy());
    assert_eq!((at(&d, 200, 100), at(&d, 395, 295)), (0x00ff00, 0xff0000));

    // Mouse, keyboard, menu, colours, size.
    let r = d.front_rect().unwrap();
    d.pointer(r.x + 100, r.y + 38 + 50); d.button(true, false); d.button(false, false);
    until(&mut d, "the mark", |d| at(d, 101, 51) == 0x0000ff);
    keys(&mut d, "ab"); title(&mut d, "Demo ab");
    d.set_mods(Mods { cmd: true, ..Default::default() }); d.key(Key::Char('k')); d.set_mods(Mods::default());
    title(&mut d, "Demo ab[7]");
    d.key_up(Key::Char('b')); title(&mut d, "Demo ab[7]^b"); d.key_up(Key::Char('b'));
    keys(&mut d, "w"); title(&mut d, "Demo ab[7]^bworked");
    keys(&mut d, "s"); until(&mut d, "another size", |d| d.front_rect().is_some_and(|r| (r.w, r.h) == (500, 338)));
    until(&mut d, "a picture for it", |d| at(d, 495, 295) == 0xff0000);
    let mut dark = Settings::default(); dark.dark = true;
    d.change_settings(dark);
    until(&mut d, "dark colours", |d| at(d, 200, 100) == 0x000040);
    // Dragged to many sizes as fast as it goes.
    let r = d.front_rect().unwrap();
    d.pointer(r.right() - 1, r.bottom() - 1); d.button(true, false);
    for i in 0..60 { d.pointer(r.right() - i * 3 % 70, r.bottom() + i % 40); for (id, _) in d.fds() { d.readable(id) } d.render(); std::thread::sleep(Duration::from_millis(1)) }
    d.button(false, false);
    until(&mut d, "the last size", |d| { let r = d.front_rect().unwrap(); at(d, r.w - 5, r.h - 38 - 5) == 0xff0000 || at(d, r.w - 9, r.h - 38 - 9) == 0xff0000 });

    // The clipboard both ways, between two processes, and a file that belongs to the program.
    keys(&mut d, "c");
    let f = root.join("x.demo");
    std::fs::write(&f, "").unwrap();
    until(&mut d, "the copy", |d| d.clipboard() == "from the program");
    d.open(desktop::programs::opener(&f), Some(f.clone()));
    title(&mut d, &format!("Demo {}", f.display()));
    keys(&mut d, "v"); title(&mut d, "Demo from the program");
    // Let go while another window is in front: the one that got the key hears it.
    d.key_up(Key::Char('a'));
    // Nothing unsaved: it just closes. Then one that closes itself.
    let n = |d: &Desktop| d.fds().len();
    let close = |d: &mut Desktop| { d.set_mods(Mods { cmd: true, ..Default::default() }); d.key(Key::Char('w')); d.set_mods(Mods::default()) };
    assert_eq!(n(&d), 2); close(&mut d); assert_eq!(n(&d), 1);
    // Unsaved work: it is asked, and stays.
    keys(&mut d, "d"); std::thread::sleep(Duration::from_millis(50)); until(&mut d, "a turn", |_| true);
    std::thread::sleep(Duration::from_millis(50)); until(&mut d, "a turn", |_| true);
    close(&mut d); title(&mut d, "Demo ab[7]^bworked^a?"); assert_eq!(n(&d), 1);
    keys(&mut d, "q"); until(&mut d, "closing", |d| n(d) == 0);
    // Impossible places change nothing. A crash takes the window with it and nothing else.
    d.open(kind, None); title(&mut d, "Demo ");
    keys(&mut d, "f"); title(&mut d, "Demo f");
    keys(&mut d, "x");
    until(&mut d, "the crash", |d| n(d) == 0);
    assert!(d.notices().iter().any(|t| t.contains("Demo berhenti tiba-tiba")));
    // One that hangs with unsaved work never holds the desktop up, and can be closed by asking twice.
    d.open(kind, None); title(&mut d, "Demo "); keys(&mut d, "d"); until(&mut d, "a turn", |_| true);
    std::thread::sleep(Duration::from_millis(100)); until(&mut d, "a turn", |_| true);
    keys(&mut d, "h"); std::thread::sleep(Duration::from_millis(50));
    let t = Instant::now();
    for i in 0..200_000 { d.pointer(300 + i % 300, 300) }
    close(&mut d);
    assert!(t.elapsed() < Duration::from_secs(4) && n(&d) == 1, "{:?}", t.elapsed());
    std::thread::sleep(Duration::from_millis(3100));
    close(&mut d); assert_eq!(n(&d), 0);
    // Removed: gone from the list, and a window can no longer be opened.
    std::fs::remove_file(apps.join("demo.desktop")).unwrap();
    std::thread::sleep(Duration::from_millis(1100)); d.tick();
    assert!(!AppKind::all().contains(&kind));
    std::fs::remove_dir_all(root).unwrap();
}
