// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! Other computers, as seen from the desktop. `smb.sh` and a thread play their part.
mod common;
use common::*;
use desktop::{app::*, apps::{files, remote::Remote}, sharing::Sharing, wire::*, wm::*};
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

fn place() -> &'static PathBuf {
    static PLACE: OnceLock<PathBuf> = OnceLock::new();
    PLACE.get_or_init(|| {
        let d = std::env::temp_dir().join(format!("sigeros-network-{}", std::process::id()));
        // Files lists the shared folder too, once there is one; the tests share a home.
        for f in ["home/Unduhan", "home/Publik"] { std::fs::create_dir_all(d.join(f)).unwrap() }
        std::fs::create_dir_all(d.join("net/budi/pc/Foto Lama/Liburan")).unwrap();
        std::fs::write(d.join("net/budi/pc/Foto Lama/pantai.jpg"), "gambar").unwrap();
        std::fs::write(d.join("mounts"), "").unwrap();
        std::env::set_var("HOME", d.join("home"));
        std::env::set_var("USER", "budi");
        std::env::set_var("SIGEROS_TEST", &d);
        std::env::set_var("AMR_SMB", concat!(env!("CARGO_MANIFEST_DIR"), "/tests/smb.sh"));
        d
    })
}
fn desktop(lang: usize) -> Desktop {
    let d = place();
    files::pretend(d.join("mounts"), d.join("net"));
    let mut d = Desktop::new(1280, 800, Settings { lang, ..Default::default() });
    d.save_settings = false;
    d
}
fn at(d: &mut Desktop, x: i32, y: i32) { let r = d.front_rect().unwrap(); click(d, r.x + x, r.y + 38 + y); settle(d) }
fn wait(d: &mut Desktop) { for _ in 0..3 { settle(d) } }

/// From an address to a file of another computer, and back out again.
#[test]
fn folders_of_others() {
    let mut d = desktop(0);
    d.open(AppKind::Network, None);
    settle(&mut d);
    keys(&mut d, "\\\\lain\n");
    wait(&mut d);
    shot(&d.frame, "network-unreachable");
    d.set_mods(Mods { cmd: true, ..Default::default() });
    d.key(Key::Backspace);
    d.set_mods(Mods::default());
    keys(&mut d, "smb://budi@pc");
    d.key(Key::Tab);
    d.key(Key::Tab);
    keys(&mut d, "salah\n");
    wait(&mut d);
    shot(&d.frame, "network-wrong");
    d.set_mods(Mods { cmd: true, ..Default::default() });
    d.key(Key::Backspace);
    d.set_mods(Mods::default());
    keys(&mut d, "rahasia\n");
    wait(&mut d);
    shot(&d.frame, "network-shares");
    assert_damage_is_complete(&mut d, "shares");
    at(&mut d, 300, 300); // the first one
    wait(&mut d);
    shot(&d.frame, "network-files");
    assert_damage_is_complete(&mut d, "files");
    assert_eq!(std::fs::read_to_string(place().join("home/.config/network.conf")).unwrap(), "files\tpc/Foto Lama\tbudi\n");

    // Copy to this computer. Nothing is selected yet, and files come after folders.
    d.key(Key::Right);
    d.key(Key::Right);
    cmd(&mut d, Key::Char('c'));
    at(&mut d, 60, 12 + 2 * 32 + 14); // Unduhan
    cmd(&mut d, Key::Char('v'));
    wait(&mut d);
    assert_eq!(std::fs::read_to_string(place().join("home/Unduhan/pantai.jpg")).unwrap(), "gambar");
    // And from here to there.
    d.key(Key::Right);
    cmd(&mut d, Key::Char('c'));
    at(&mut d, 60, 12 + 6 * 32 + 14); // the network folder
    wait(&mut d);
    cmd(&mut d, Key::Char('v'));
    wait(&mut d);
    let there = place().join("net/budi/pc/Foto Lama");
    assert_eq!(std::fs::read_to_string(there.join("pantai 2.jpg")).unwrap(), "gambar");
    // Deleting there is for good, so it asks.
    keys(&mut d, "p");
    d.key(Key::Delete);
    settle(&mut d);
    shot(&d.frame, "network-delete");
    d.key(Key::Enter);
    wait(&mut d);
    assert_eq!(std::fs::read_dir(&there).unwrap().count(), 2);
    assert_damage_is_complete(&mut d, "deleted");

    at(&mut d, 168 - 25, 12 + 6 * 32 + 14); // let go of it
    wait(&mut d);
    d.pointer(5, 400);
    std::thread::sleep(Duration::from_millis(700));
    wait(&mut d);
    shot(&d.frame, "network-ejected");
    assert_eq!(std::fs::read_to_string(place().join("mounts")).unwrap(), "");
}

/// Both pages in every language, with everything switched on. Buttons check in a debug build that their text fits.
#[test]
fn sharing_in_every_language() {
    place();
    std::thread::scope(|t| for (i, (code, _)) in desktop::lang::LANGS.iter().enumerate() { t.spawn(move || {
        let mut d = desktop(i);
        d.open(AppKind::Network, None);
        settle(&mut d);
        shot(&d.frame, &format!("network-{code}-connect"));
        at(&mut d, 60, 60);
        shot(&d.frame, &format!("network-{code}-share"));
        assert_damage_is_complete(&mut d, code);
        d.open(AppKind::Settings, None);
        at(&mut d, 60, 24 + 3 * 34);
        at(&mut d, 230, 440 - 40); // to the same window
        shot(&d.frame, &format!("network-{code}-settings"));
        for (n, why) in [Reason::Unreachable, Reason::Login, Reason::Unsupported, Reason::NewIdentity, Reason::Ended, Reason::Other].into_iter().enumerate() {
            let (ours, mut theirs) = UnixStream::pair().unwrap();
            theirs.write_all(&Tell::Failed(why, "xyz".into()).encode()).unwrap();
            d.show(AppKind::Remote, Box::new(Remote::with_link(Start { host: "komputer-kantor".into(), ..Default::default() }, ours)));
            settle(&mut d);
            shot(&d.frame, &format!("network-{code}-failed-{n}"));
        }
    }); });
}

#[test]
fn switching_sharing_on() {
    let mut d = desktop(0);
    d.open(AppKind::Network, None);
    settle(&mut d);
    at(&mut d, 60, 60);
    assert_eq!(Sharing::load(), Sharing::default());
    at(&mut d, 640 - 60, 56 + 22);
    at(&mut d, 640 - 60, 56 + 184 + 12 + 22);
    let s = Sharing::load();
    assert!(s.files && s.screen && s.files_password.len() == 8 && s.screen_password.len() == 8, "{s:?}");
    shot(&d.frame, "network-share-on");
    assert_damage_is_complete(&mut d, "sharing");
    at(&mut d, 640 - 70, 56 + 184 - 24);
    let n = Sharing::load();
    assert!(n.files_password != s.files_password && n.screen_password == s.screen_password);
    at(&mut d, 640 - 60, 56 + 22);
    assert!(!Sharing::load().files && Sharing::load().screen);
}

/// The window of another computer: its picture, and what it gets to know of the mouse and the keyboard.
#[test]
fn a_remote_screen() {
    let mut d = desktop(0);
    let (ours, mut theirs) = UnixStream::pair().unwrap();
    theirs.set_nonblocking(true).unwrap();
    let start = Start { host: "pc".into(), user: "budi".into(), password: "rahasia".into(), ..Default::default() };
    d.open(AppKind::Calc, None);
    d.show(AppKind::Remote, Box::new(Remote::with_link(start.clone(), ours)));
    settle(&mut d);
    shot(&d.frame, "remote-waiting");
    assert!(!d.raw_key(30, true), "there is nobody to type to yet");
    // Twice as wide as the window, so it is shown at half its size.
    let (w, h) = (2048u16, 600u16);
    let px = (0..h as u32).flat_map(|y| (0..w as u32).map(move |x| 0xff000000 | (x / 8) << 16 | (y * 255 / 600) << 8 | if (x / 64 + y / 64) % 2 == 0 { 200 } else { 60 })).collect();
    let mut m = Tell::Size(w, h).encode();
    m.extend(Tell::Pixels { x: 0, y: 0, w, h, px }.encode());
    m.extend(Tell::Pixels { x: 2000, y: 599, w: 100, h: 1, px: vec![0; 100] }.encode()); // outside: ignored
    let end = Instant::now() + Duration::from_secs(20);
    let mut at = 0;
    while at < m.len() {
        match theirs.write(&m[at..]) { Ok(n) => at += n, Err(e) => assert_eq!(e.kind(), std::io::ErrorKind::WouldBlock) }
        for (id, _) in d.fds() { d.readable(id) }
        assert!(Instant::now() < end, "the window does not read");
    }
    settle(&mut d);
    shot(&d.frame, "remote-picture");
    assert_damage_is_complete(&mut d, "picture");

    let r = d.front_rect().unwrap();
    let view = (r.x, r.y + 38 + (r.h - 38 - 300) / 2);
    d.pointer(view.0 + 512, view.1 + 150);
    d.button(true, true);
    d.button(false, true);
    d.wheel(-1);
    assert!(d.raw_key(42, true) && d.raw_key(30, true));
    d.raw_key(30, false);
    // Super+Tab is for this computer. The keys that are still down are let go there all the same.
    d.set_mods(Mods { cmd: true, ..Default::default() });
    assert!(!d.raw_key(15, true));
    d.key(Key::Tab);
    d.set_mods(Mods::default());
    assert!(!d.raw_key(31, true), "the calculator is in front");
    d.raw_key(31, false);
    d.raw_key(42, false);
    settle(&mut d);
    let (mut b, mut got) = (vec![0; 9000], vec![]);
    let n = theirs.read(&mut b).unwrap();
    b.truncate(n);
    while let Some(a) = Ask::take(&mut b).unwrap() { got.push(a) }
    let key = |code, down| Ask::Key { code, down };
    let p = |buttons| Ask::Pointer { x: 1024, y: 300, buttons };
    assert_eq!(got[0], Ask::Start(start));
    assert_eq!(got[got.len() - 8..], [p(0), p(4), p(0), Ask::Wheel(-1), key(42, true), key(30, true), key(30, false), key(42, false)]);

    drop(theirs);
    cmd(&mut d, Key::Tab);
    settle(&mut d);
    shot(&d.frame, "remote-ended");
    assert_damage_is_complete(&mut d, "ended");
}
