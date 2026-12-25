//! The window that installs and removes programs. A script stands in for sudo and checks the password.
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

#[test] fn the_password_is_asked_for() {
    let root = std::env::temp_dir().join(format!("azzros-packages-{}", std::process::id()));
    fs::create_dir_all(root.join("bin")).unwrap();
    std::env::set_var("AZZROS_ROOT", &root);
    std::env::set_var("HOME", &root);
    std::env::set_var("USER", "budi");
    let pack = |name: &str, version: &str| {
        let c = format!("Package: {name}\nVersion: {version}\nArchitecture: all\nMaintainer: Budi <budi@example.org>\nDescription: A thing\n");
        let p = root.join(format!("{name}_{version}.deb"));
        fs::write(&p, mkdeb::build(&c, vec![Item { path: format!("usr/bin/{name}"), mode: 0o755, what: What::File(name.into()) }], 1)).unwrap();
        p
    };
    let said = root.join("said");
    fs::write(root.join("bin/sudo"), format!("#!/bin/sh\nread p\nif [ \"$p\" != rahasia ]; then echo 'sudo: wrong password' >&2; exit 1; fi\necho \"$@\" >> '{}'\ncase \"$4\" in *taken*) echo \"dpkg: $4: /usr/bin/x belongs to the package other\" >&2; exit 1;; esac\n[ \"$3\" = -r ] && rm '{}'\nexit 0\n", said.display(), root.join("var/lib/dpkg/status").display())).unwrap();
    fs::set_permissions(root.join("bin/sudo"), std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let log = || fs::read_to_string(&said).unwrap_or_default();

    let mut d = Desktop::new(1000, 700, Settings::default());
    d.save_settings = false;
    // A wrong password changes nothing and can be corrected; the package name is only for the list.
    let deb = pack("thing", "1.0");
    d.open(AppKind::Packages, Some(deb.clone())); settle(&mut d);
    keys(&mut d, "salah\n"); std::thread::sleep(Duration::from_millis(300)); settle(&mut d);
    shot(&d.frame, "package-wrong-password");
    assert!(log().is_empty() && d.notices().is_empty());
    keys(&mut d, "rahasia\n");
    until(&mut d, "the installation", |d| d.notices().iter().any(|t| t.contains("thing sudah terpasang")));
    assert_eq!(log(), format!("-S dpkg -i {}\n", deb.display()));
    cmd(&mut d, Key::Char('w')); settle(&mut d);

    // What dpkg refuses is explained in the user's language, and not reported as done.
    d.open(AppKind::Packages, Some(pack("taken", "1.0"))); settle(&mut d);
    keys(&mut d, "rahasia\n"); std::thread::sleep(Duration::from_millis(300)); settle(&mut d);
    shot(&d.frame, "package-refused");
    assert!(log().lines().count() == 2 && !d.notices().iter().any(|t| t.contains("taken")));
    cmd(&mut d, Key::Char('w')); settle(&mut d);

    // Removing: the button in the list, then the password.
    deb::System::new(&root, "0.1.0").install(&deb, false).unwrap();
    d.open(AppKind::Packages, None); settle(&mut d);
    let r = d.front_rect().unwrap();
    click(&mut d, r.right() - 70, r.y + 38 + 38); settle(&mut d);
    shot(&d.frame, "package-remove");
    keys(&mut d, "rahasia\n");
    until(&mut d, "the removal", |d| d.notices().iter().any(|t| t.contains("thing sudah dihapus")));
    assert!(log().ends_with("-S dpkg -r thing\n"));
    fs::remove_dir_all(root).unwrap();
}
