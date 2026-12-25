// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! The updates page, against a stand-in for the `update` command. In a file of its own because it sets the environment.
use desktop::{app::*, wm::*};
use std::time::Duration;
mod common;
use common::*;

/// An installation from the first click to the restart, including a window that is closed on the way.
#[test]
fn an_update() {
    let run = std::env::temp_dir().join(format!("sigeros-run-{}", std::process::id()));
    std::fs::create_dir_all(&run).unwrap();
    std::env::set_var("AMR_UPDATE", concat!(env!("CARGO_MANIFEST_DIR"), "/tests/update.sh"));
    std::env::set_var("AMR_UPDATE_RUN", &run);
    let mut d = Desktop::new(1280, 800, Settings::default());
    d.save_settings = false;
    let page = |d: &mut Desktop| { d.open(AppKind::Settings, None); let (x, y) = d.front_origin().unwrap(); click(d, x + 60, y + 38 + 24 + 5 * 34); for _ in 0..3 { settle(d) } (x, y + 38) };
    let main = |d: &mut Desktop, (x, y)| { click(d, x + 250, y + 368); for _ in 0..4 { settle(d) } };
    // Somebody who can install it is told about a new version, once.
    let watch = |d: &mut Desktop| { d.watch = Some(desktop::apps::update::Watch::after(Duration::ZERO)); for _ in 0..12 { settle(d) } d.watch = None; };
    watch(&mut d);
    assert_eq!(d.notices(), ["SigerOS 0.2.1 tersedia. Pasang di Pengaturan."]);
    shot(&d.frame, "update-0-notice");
    // The page looks by itself when it is opened.
    let at = page(&mut d);
    for _ in 0..4 { settle(&mut d) }
    shot(&d.frame, "update-1-found");
    main(&mut d, at); // install; the stand-in leaves the report to us
    let me = std::process::id();
    let report = |t: &str| std::fs::write(run.join("log"), format!("pid {me}\nlog Get:1 http://example.com/pool/sigeros-system_0.2.1_arm64.deb system 0.2.1 [3.1 MB]\n{t}")).unwrap();
    for n in [1_000_000, 1_600_000, 2_300_000] { report(&format!("stage download {} {n} 3300000\n", n / 33000)); for _ in 0..3 { settle(&mut d) } }
    shot(&d.frame, "update-2-download");
    click(&mut d, at.0 + 630, at.1 + 368); // details
    settle(&mut d);
    shot(&d.frame, "update-3-details");
    // The work goes on without the window.
    cmd(&mut d, Key::Char('w'));
    settle(&mut d);
    std::fs::write(run.join("busy"), "").unwrap();
    let at = page(&mut d);
    for _ in 0..3 { settle(&mut d) }
    shot(&d.frame, "update-4-again");
    // It stops without a last word, as after a crash, and can be resumed.
    std::fs::remove_file(run.join("busy")).unwrap();
    std::fs::write(run.join("job"), "").unwrap();
    std::fs::write(run.join("log"), "pid 999999\nstage download 70 2300000 3300000\n").unwrap();
    for _ in 0..6 { settle(&mut d) }
    shot(&d.frame, "update-5-resume");
    main(&mut d, at);
    std::fs::remove_file(run.join("job")).unwrap();
    std::fs::write(run.join("pending"), "").unwrap();
    report("log Self-test of the new version passed\ndone system 0.2.1\n");
    for _ in 0..6 { settle(&mut d) }
    shot(&d.frame, "update-6-restart");
    assert_damage_is_complete(&mut d, "update");
    // Somebody who is not an administrator can look for updates, but has no button that changes anything.
    std::fs::remove_file(run.join("pending")).unwrap();
    std::fs::write(run.join("guest"), "").unwrap();
    cmd(&mut d, Key::Char('w'));
    settle(&mut d);
    let at = page(&mut d);
    for _ in 0..4 { settle(&mut d) }
    main(&mut d, at);
    for _ in 0..2 { settle(&mut d) }
    shot(&d.frame, "update-7-guest");
    while !d.notices().is_empty() { settle(&mut d) }
    watch(&mut d);
    assert!(d.notices().is_empty());
    let calls = std::fs::read_to_string(run.join("calls")).unwrap();
    assert_eq!(calls.lines().filter(|l| !l.starts_with("status")).collect::<Vec<_>>(), ["check system -m", "check -m", "start system kernel -m", "start resume -m", "check -m", "check -m", "check system -m"]);
    std::fs::remove_dir_all(run).unwrap();
}
