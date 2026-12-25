// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

use deb::{archive::*, *};
use mkdeb::{Item, What};
use std::fs;
use std::path::{Path, PathBuf};

fn dir(name: &str) -> PathBuf { let d = std::env::temp_dir().join(format!("sigeros-deb-{}-{name}", std::process::id())); let _ = fs::remove_dir_all(&d); fs::create_dir_all(d.join("bin")).unwrap(); d }
fn file(path: &str, data: &str) -> Item { Item { path: path.into(), mode: if path.contains("bin/") { 0o755 } else { 0o644 }, what: What::File(data.into()) } }
fn control(name: &str, version: &str, more: &str) -> String { format!("Package: {name}\nVersion: {version}\nArchitecture: arm64\nMaintainer: x\n{more}Description: A thing\n that does things\n") }
fn make(at: &Path, name: &str, version: &str, more: &str, items: Vec<Item>) -> PathBuf { let p = at.join(format!("{name}_{version}.deb")); fs::write(&p, mkdeb::build(&control(name, version, more), items, 1)).unwrap(); p }
fn tree(root: &Path) -> Vec<String> {
    fn go(d: &Path, root: &Path, v: &mut Vec<String>) { for e in fs::read_dir(d).unwrap().flatten() { let p = e.path(); if e.file_type().unwrap().is_dir() { go(&p, root, v) } else { v.push(p.strip_prefix(root).unwrap().to_string_lossy().into()) } } }
    let mut v = vec![]; for d in ["usr", "etc", "opt"] { if root.join(d).exists() { go(&root.join(d), root, &mut v) } } v.sort(); v
}

#[test] fn install_update_restart_remove() {
    let r = dir("life");
    let s = System::new(&r, "0.1.0");
    let a = make(&r, "sheet", "1.0", "Depends: sigeros (>= 0.1)\n", vec![file("usr/bin/sheet", "one"), file("usr/share/sheet/old", "x"), file("etc/sheet.conf", "c"), Item { path: "usr/bin/s".into(), mode: 0o777, what: What::Link("sheet".into()) }]);
    let c = s.install(&a, false).unwrap();
    assert_eq!((c.name(), c.version(), c.summary(), c.size()), ("sheet", "1.0", "A thing", 4096));
    assert_eq!(tree(&r), ["etc/sheet.conf", "usr/bin/s", "usr/bin/sheet", "usr/share/sheet/old"]);
    assert_eq!(fs::read_to_string(r.join("usr/bin/s")).unwrap(), "one");
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(fs::metadata(r.join("usr/bin/sheet")).unwrap().permissions().mode() & 0o777, 0o755);
    // A newer version takes the place of the old one, and what it no longer has goes away.
    let b = make(&r, "sheet", "1.1", "", vec![file("usr/bin/sheet", "two"), file("usr/share/sheet/new", "y")]);
    s.install(&b, false).unwrap();
    assert_eq!(tree(&r), ["usr/bin/sheet", "usr/share/sheet/new"]);
    assert_eq!(s.installed().len(), 1);
    assert!(fs::read_to_string(r.join("var/lib/dpkg/status")).unwrap().contains("Status: install ok installed"));
    // A restart: everything but /data is new.
    for d in ["usr", "etc", "var"] { let _ = fs::remove_dir_all(r.join(d)); }
    fs::write(r.join("data/packages/half.new"), "x").unwrap();
    fs::write(r.join("data/packages/broken.deb"), "x").unwrap();
    let wrong = s.restore();
    assert_eq!((wrong.len(), wrong[0].0.as_str()), (1, "broken.deb"));
    assert!(!r.join("data/packages/half.new").exists());
    assert_eq!(fs::read_to_string(r.join("usr/bin/sheet")).unwrap(), "two");
    assert_eq!(s.find("sheet").unwrap().version(), "1.1");
    // Left by `run.sh --install` for the next start.
    fs::create_dir_all(r.join("data/packages/new")).unwrap();
    fs::copy(make(&r, "extra", "1", "", vec![file("usr/bin/extra", "e")]), r.join("data/packages/new/extra.deb")).unwrap();
    s.restore();
    assert!(s.find("extra").is_some() && r.join("data/packages/extra.deb").exists() && !r.join("data/packages/new/extra.deb").exists());
    s.remove("extra", false).unwrap();
    s.remove("sheet", false).unwrap();
    assert!(tree(&r).is_empty() && s.installed().is_empty() && !r.join("data/packages/sheet.deb").exists() && !r.join("usr/share/sheet").exists());
    assert!(matches!(s.remove("sheet", false), Err(Problem::NotInstalled(_))));
    fs::remove_dir_all(r).unwrap();
}

#[test] fn problems_are_recognised_again() {
    let own = |s: &str| Some(s.to_string());
    for p in [Problem::Architecture("riscv64".into()), Problem::Needs("libc6 (>= 2.31)".into()), Problem::Taken { path: "usr/a b".into(), owner: own("x") }, Problem::Taken { path: "etc/passwd".into(), owner: None },
              Problem::NeededBy("user".into()), Problem::NotInstalled("lib".into()), Problem::Io(std::io::Error::other("the disk is full"))] {
        assert_eq!(format!("{:?}", Problem::parse(&p.to_string())), format!("{p:?}"));
    }
}

#[test] fn what_may_not_be_installed() {
    let r = dir("no");
    let s = System::new(&r, "0.1.0");
    fs::write(r.join("bin/amros"), "system").unwrap();
    let mut n = 0;
    let mut one = |more: &str, items: Vec<Item>| { n += 1; s.install(&make(&r, &format!("p{n}"), "1", more, items), false) };
    assert!(matches!(one("Depends: libc6 (>= 2.31)\n", vec![]), Err(Problem::Needs(d)) if d == "libc6 (>= 2.31)"));
    assert!(matches!(one("", vec![file("bin/amros", "evil")]), Err(Problem::Taken { owner: None, .. })));
    for p in ["home/x", "data/packages/z.deb", "init", "usr", "proc/x", "../x", "usr/../../x"] { assert!(matches!(one("", vec![file(p, "evil")]), Err(Problem::Io(_))), "{p}") }
    // A link to elsewhere and then a file "in" it.
    assert!(one("", vec![Item { path: "usr/a".into(), mode: 0, what: What::Link("/etc".into()) }, file("usr/a/passwd", "evil")]).is_err());
    assert!(one("", vec![file("usr/share/shared", "1")]).is_ok());
    // Programs made before the system got its present name ask for the former one.
    assert!(one("Depends: azzros (>= 0.1.0), sigeros (>= 0.1.0)\n", vec![]).is_ok());
    assert!(matches!(one("", vec![file("usr/share/shared", "2")]), Err(Problem::Taken { owner: Some(_), .. })));
    assert_eq!(fs::read_to_string(r.join("bin/amros")).unwrap(), "system");
    assert_eq!(tree(&r), ["usr/share/shared"]);
    fs::write(r.join("other.deb"), mkdeb::build("Package: other\nVersion: 1\nArchitecture: riscv64\nDescription: x\n", vec![], 1)).unwrap();
    assert!(matches!(s.install(&r.join("other.deb"), false), Err(Problem::Architecture(a)) if a == "riscv64"));
    // One package needs another: that one has to stay.
    let lib = make(&r, "lib", "1", "Provides: thing (= 3)\n", vec![file("usr/lib/x", "")]);
    let user = make(&r, "user", "1", "Depends: thing (>= 2)\n", vec![file("usr/lib/y", "")]);
    assert!(s.install(&user, false).is_err());
    s.install(&lib, false).unwrap(); s.install(&user, false).unwrap();
    assert!(matches!(s.remove("lib", false), Err(Problem::NeededBy(p)) if p == "user"));
    s.remove("user", false).unwrap(); s.remove("lib", false).unwrap();
    fs::remove_dir_all(r).unwrap();
}

#[test] fn large_files_stay_on_the_disk() {
    let r = dir("large");
    // Users see the kept packages in another place than where they lie.
    std::os::unix::fs::symlink(r.join("data/packages"), r.join("shown")).unwrap();
    let s = System { shown: Some(r.join("shown")), ..System::new(&r, "0.1.0") };
    let big = |seed: u32| -> String { (0..LARGE as u32 / 4 + 9).map(|i| format!("{:04x}", (i ^ seed) & 0xffff)).collect() };
    let long = format!("usr/share/{}/{}", "a".repeat(90), "b".repeat(90));
    let pack = |v: &str, seed: u32| make(&r, "browser", v, "", vec![Item { path: "usr/lib/browser/engine".into(), mode: 0o755, what: What::File(big(seed).into()) }, file("usr/bin/browser", v), file(&long, "long"), Item { path: "usr/lib/b".into(), mode: 0o777, what: What::Link("browser".into()) }]);
    let ok = |seed: u32| fs::read_to_string(r.join("usr/lib/browser/engine")).is_ok_and(|t| t == big(seed)) && fs::symlink_metadata(r.join("usr/lib/browser/engine")).unwrap().is_symlink() && fs::read_to_string(r.join(&long)).unwrap() == "long" && fs::read_to_string(r.join("usr/lib/b/engine")).is_ok_and(|t| t == big(seed));
    let stored = || fs::read_dir(r.join("data/packages/browser.d")).map_or(0, |d| d.count());
    s.install(&pack("1", 1), false).unwrap();
    assert!(ok(1) && stored() == 1);
    assert!(fs::read_link(r.join("usr/lib/browser/engine")).unwrap().starts_with(r.join("shown/browser.d")));
    assert!(fs::metadata(r.join("data/packages/browser.deb")).unwrap().len() < 20_000);
    s.install(&pack("2", 2), false).unwrap();
    assert!(ok(2) && stored() == 1);
    // Restarting, and installing the kept package once more, change nothing.
    for d in ["usr", "var"] { fs::remove_dir_all(r.join(d)).unwrap() }
    fs::write(r.join("data/packages/browser.d/77"), "left over").unwrap();
    assert!(s.restore().is_empty());
    assert!(ok(2) && stored() == 1 && s.find("browser").unwrap().version() == "2");
    s.install(&r.join("data/packages/browser.deb"), false).unwrap();
    assert!(ok(2) && stored() == 1);
    s.remove("browser", false).unwrap();
    assert!(tree(&r).is_empty() && !r.join("data/packages/browser.d").exists());
    fs::remove_dir_all(r).unwrap();
}

#[test] fn damaged_packages_change_nothing() {
    let r = dir("damaged");
    let s = System::new(&r, "0.1.0");
    let text: String = (0..3000).map(|i| format!("{} ", i * 7919 % 1000)).collect();
    let good = fs::read(make(&r, "good", "1", "", vec![file("usr/share/good", &text)])).unwrap();
    let p = r.join("bad.deb");
    let mut accepted = 0;
    for i in 0..good.len() {
        for cut in [false, true] {
            let mut b = good.clone();
            if cut { b.truncate(i) } else { b[i] ^= 1 << (i % 8) }
            fs::write(&p, b).unwrap();
            if i % 7 > 0 { continue }
            match s.install(&p, false) {
                // A few bits matter to nobody, such as the dates in the headers.
                Ok(c) => { accepted += 1; assert!(fs::read_to_string(r.join("usr/share/good")).unwrap() == text, "byte {i} changed the contents"); s.remove(c.name(), true).unwrap() }
                Err(_) => assert!(tree(&r).is_empty() && s.installed().is_empty(), "byte {i} cut {cut}: {:?}", tree(&r)),
            }
        }
    }
    println!("{accepted} accepted of {}", good.len() / 7 * 2);
    fs::remove_dir_all(r).unwrap();
}

/// Packages made by others, named in DEBS: nothing but reading them. The three ways of compressing all occur there.
#[test] #[ignore] fn others() {
    for p in std::env::var("DEBS").unwrap().split(':') {
        let (c, scripts) = info(Path::new(p)).unwrap();
        let (mut n, mut size) = (0, 0);
        walk(Path::new(p), "data", &mut |e, r| { let mut v = vec![]; std::io::Read::read_to_end(r, &mut v)?; assert_eq!(v.len() as u64, e.size); n += 1; size += e.size; Ok(()) }).unwrap();
        println!("{} {} {} scripts {scripts}: {n} entries, {size} bytes; needs {:?}", c.name(), c.version(), c.get("Architecture"), c.get("Depends"));
    }
}
