// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! The window that installs and removes programs. A script stands in for `dpkg`, which decides what may be installed.
mod common;
use common::*;
use desktop::{app::*, wm::Desktop};
use mkdeb::{Item, What};
use std::fs;
use std::time::{Duration, Instant};

fn until(d: &mut Desktop, what: &str, mut f: impl FnMut(&Desktop) -> bool) {
    let end = Instant::now() + Duration::from_secs(8);
    while !f(d) { assert!(Instant::now() < end, "{what} did not happen: {:?}", d.notices()); d.tick(); d.render(); std::thread::sleep(Duration::from_millis(5)) }
}

#[test] fn only_what_the_store_knows() {
    let root = std::env::temp_dir().join(format!("sigeros-packages-{}", std::process::id()));
    fs::create_dir_all(root.join("bin")).unwrap();
    std::env::set_var("AZZROS_ROOT", &root);
    std::env::set_var("HOME", &root);
    let pack = |name: &str, version: &str| {
        let c = format!("Package: {name}\nVersion: {version}\nArchitecture: all\nMaintainer: Budi <budi@example.org>\nDescription: A thing\n");
        let p = root.join(format!("{name}_{version}.deb"));
        fs::write(&p, mkdeb::build(&c, vec![Item { path: format!("usr/bin/{name}"), mode: 0o755, what: What::File(name.into()) }], 1)).unwrap();
        p
    };
    let said = root.join("said");
    fs::write(root.join("bin/dpkg"), format!("#!/bin/sh\necho \"$@\" >> '{}'\ncase \"$2\" in *taken*) echo \"dpkg: $2: /usr/bin/x belongs to the package other\" >&2; exit 1;; *new*) echo \"dpkg: $2: {}\" >&2; exit 1;; esac\n", said.display(), deb::UNAPPROVED)).unwrap();
    fs::set_permissions(root.join("bin/dpkg"), std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let log = || fs::read_to_string(&said).unwrap_or_default();

    let mut d = Desktop::new(1000, 700, Settings::default());
    d.save_settings = false;
    let deb = pack("thing", "1.0");
    d.open(AppKind::Packages, Some(deb.clone())); settle(&mut d);
    keys(&mut d, "\n");
    until(&mut d, "the installation", |d| d.notices().iter().any(|t| t.contains("thing sudah terpasang")));
    assert_eq!(log(), format!("-i {}\n", deb.display()));
    cmd(&mut d, Key::Char('w')); settle(&mut d);

    // What dpkg refuses is explained in the user's language, and not reported as done.
    for (i, name) in ["taken", "new"].into_iter().enumerate() {
        d.open(AppKind::Packages, Some(pack(name, "1.0"))); settle(&mut d);
        keys(&mut d, "\n"); std::thread::sleep(Duration::from_millis(300)); settle(&mut d);
        shot(&d.frame, &format!("package-{name}"));
        assert!(log().lines().count() == 2 + i && !d.notices().iter().any(|t| t.contains(name)));
        cmd(&mut d, Key::Char('w')); settle(&mut d);
    }

    // Removing: the button in the list asks once more.
    deb::System::new(&root, "0.1.0").install(&deb, false).unwrap();
    d.open(AppKind::Packages, None); settle(&mut d);
    let r = d.front_rect().unwrap();
    click(&mut d, r.right() - 70, r.y + 38 + 38); settle(&mut d);
    shot(&d.frame, "package-remove");
    assert_eq!(log().lines().count(), 3);
    click(&mut d, r.right() - 70, r.y + 38 + 38);
    until(&mut d, "the removal", |d| d.notices().iter().any(|t| t.contains("thing sudah dihapus")));
    assert!(log().ends_with("-r thing\n"));
    fs::remove_dir_all(root).unwrap();
}
