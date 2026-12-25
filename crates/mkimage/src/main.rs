// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! Puts the kernel, drivers, userland and boot program together into a disk image.
use kpkg::drivers::{Cpio, Tree};
use std::collections::BTreeSet;
use std::error::Error;
use std::fs;
use std::io::{Cursor, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

type Res<T> = Result<T, Box<dyn Error>>;

fn read_tree(root: &Path) -> Res<(PathBuf, Tree)> {
    let mods = root.join("lib/modules");
    let root = fs::read_dir(&mods).map_err(|e| format!("{}: {e}", mods.display()))?.flatten().map(|e| e.path()).find(|p| p.join("modules.dep").exists()).ok_or("no modules.dep in the kernel package")?;
    let tree = Tree::parse(&fs::read_to_string(root.join("modules.dep"))?, &fs::read_to_string(root.join("modules.alias"))?).ok_or("bad modules.dep")?;
    Ok((root, tree))
}

/// Where updates of the system come from, and the public key they are signed with.
struct Updates { source: String, key: String }

fn initrd(root: &Path, t: &Tree, mods: &BTreeSet<String>, amros: &[u8], now: u64, profile: &str, release: &str, updates: Option<&Updates>, programs: &[String]) -> Res<Vec<u8>> {
    let mut c = Cpio::new(now as u32);
    for d in ["bin", "dev", "etc", "home", "data", "lib", "lib/modules", "proc", "root", "run", "sys", "tmp"] { c.add(d, 0o40755, (0, 0), b"") }
    // Without a console node the kernel gives PID 1 no way to report anything.
    c.add("dev/console", 0o20600, (5, 1), b"");
    c.add("dev/null", 0o20666, (1, 3), b"");
    // Setuid root for sudo, passwd and the like; every other tool gives that up as it starts.
    c.add("bin/amros", 0o104755, (0, 0), amros);
    c.add("init", 0o120777, (0, 0), b"/bin/amros");
    c.add("etc/build-time", 0o100644, (0, 0), format!("{now}\n").as_bytes());
    c.add("etc/os-release", 0o100644, (0, 0), format!("NAME=SigerOS\nID=sigeros\nVERSION_ID={}\n", env!("CARGO_PKG_VERSION")).as_bytes());
    // A kernel update picks its drivers by the same rules as this image.
    c.add("etc/kernel-release", 0o100644, (0, 0), release.as_bytes());
    c.add("etc/profile", 0o100644, (0, 0), profile.as_bytes());
    if let Some(u) = updates {
        c.add("etc/update-source", 0o100644, (0, 0), u.source.trim().as_bytes());
        c.add("etc/update-key", 0o100644, (0, 0), u.key.as_bytes());
    }
    // Installed at the first start, and again when a newer image brings a newer one.
    if !programs.is_empty() { for d in ["usr", "usr/share", "usr/share/sigeros", "usr/share/sigeros/packages"] { c.add(d, 0o40755, (0, 0), b"") } }
    for p in programs { c.add(&format!("usr/share/sigeros/packages/{}", Path::new(p).file_name().ok_or("bad file name")?.to_string_lossy()), 0o100644, (0, 0), &fs::read(p).map_err(|e| format!("{p}: {e}"))?) }
    t.pack(mods, &mut c, |p| fs::read(root.join(p)).map_err(|e| format!("{p}: {e}")))?;
    Ok(c.finish())
}

fn squeeze(d: &[u8]) -> Res<Vec<u8>> {
    let mut e = zstd::Encoder::new(vec![], 19)?;
    e.include_checksum(true)?;
    e.set_pledged_src_size(Some(d.len() as u64))?;
    e.write_all(d)?;
    Ok(e.finish()?)
}

fn guid() -> Res<[u8; 16]> {
    let mut g = [0; 16];
    fs::File::open("/dev/urandom")?.read_exact(&mut g)?;
    g[7] = g[7] & 0x0f | 0x40;
    g[8] = g[8] & 0x3f | 0x80;
    Ok(g)
}

fn boot_volume(files: &[(&str, &[u8])]) -> Res<Vec<u8>> {
    let size: usize = files.iter().map(|f| f.1.len()).sum();
    // Computers in use have a partition of this size with people's files right behind it. A system that fits can replace theirs.
    const USUAL: usize = 18 << 20;
    let mut img = Cursor::new(vec![0u8; if size + (1 << 20) <= USUAL { USUAL } else { ((size + size / 8 + (3 << 20)) >> 20) << 20 }]);
    fatfs::format_volume(&mut img, fatfs::FormatVolumeOptions::new().volume_label(*b"AMR-BOOT   "))?;
    {
        let v = fatfs::FileSystem::new(&mut img, fatfs::FsOptions::new())?;
        for (path, data) in files {
            let mut d = v.root_dir();
            let (dirs, name) = path.rsplit_once('/').ok_or("path without a directory")?;
            for p in dirs.split('/') { d = d.create_dir(p)? }
            let mut f = d.create_file(name)?;
            f.write_all(data)?;
            f.flush()?;
        }
        v.unmount()?;
    }
    Ok(img.into_inner())
}

/// One partition of a disk image, seen as a disk of its own.
struct Slice { f: fs::File, first: u64, len: u64, at: u64 }
impl Read for Slice { fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> { self.f.seek(SeekFrom::Start(self.first + self.at))?; let n = b.len().min((self.len - self.at) as usize); let n = self.f.read(&mut b[..n])?; self.at += n as u64; Ok(n) } }
impl Write for Slice {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> { self.f.seek(SeekFrom::Start(self.first + self.at))?; let n = b.len().min((self.len - self.at) as usize); let n = self.f.write(&b[..n])?; self.at += n as u64; Ok(n) }
    fn flush(&mut self) -> std::io::Result<()> { self.f.flush() }
}
impl Seek for Slice {
    fn seek(&mut self, p: SeekFrom) -> std::io::Result<u64> {
        let to = match p { SeekFrom::Start(n) => n as i64, SeekFrom::Current(n) => self.at as i64 + n, SeekFrom::End(n) => self.len as i64 + n };
        if to < 0 || to as u64 > self.len { return Err(std::io::ErrorKind::InvalidInput.into()) }
        self.at = to as u64;
        Ok(self.at)
    }
}

/// Leave packages on the data partition of a disk that is switched off; its next start installs them.
fn put(disk: &str, debs: &[String]) -> Res<()> {
    let mut f = fs::File::options().read(true).write(true).open(disk)?;
    let mut head = vec![0; 34 * 512];
    f.read_exact(&mut head)?;
    let (_, parts) = gptlite::parse(&head).ok_or("the partition table is damaged")?;
    let p = parts.iter().find(|p| p.name == gptlite::DATA_NAME).ok_or("there is no data partition")?;
    let v = fatfs::FileSystem::new(Slice { f, first: p.first * 512, len: (p.last + 1 - p.first) * 512, at: 0 }, fatfs::FsOptions::new()).map_err(|_| "the data partition is still blank; start the computer once first")?;
    {
        let dir = v.root_dir().create_dir("packages")?.create_dir("new")?;
        for d in debs {
            let mut f = dir.create_file(Path::new(d).file_name().and_then(|n| n.to_str()).ok_or("bad file name")?)?;
            f.truncate()?;
            f.write_all(&fs::read(d)?)?;
            f.flush()?;
        }
    }
    Ok(v.unmount()?)
}

fn main() -> Res<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let [how, disk, debs @ ..] = &args[..] { if how == "--put" { return put(disk, debs) } }
    let get = |k: &str| args.iter().position(|a| a == k).and_then(|i| args.get(i + 1)).cloned();
    let need = |k: &str| get(k).ok_or(format!("missing {k}"));
    let (kdir, out) = (PathBuf::from(need("--kernel")?), need("--out")?);
    let board = match get("--profile").as_deref() { None | Some("vm") => false, Some("sbc") => true, Some(p) => return Err(format!("unknown profile {p}").into()) };
    let cmdline = get("--cmdline").unwrap_or_else(|| "quiet loglevel=3 console=tty0 vt.global_cursor_default=0 panic=10".into());
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_secs();

    let (root, tree) = read_tree(&kdir)?;
    let (mods, missing) = tree.choose(board);
    if !missing.is_empty() { eprintln!("note: not modules of this kernel (built in, or absent): {}", missing.join(", ")) }
    let vmlinuz = fs::read_dir(kdir.join("boot"))?.flatten().map(|e| e.path()).find(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("vmlinuz-"))).ok_or("no vmlinuz in the kernel package")?;
    let kernel = fs::read(vmlinuz)?;
    let (amros, loader) = (fs::read(need("--amros")?)?, fs::read(need("--loader")?)?);
    let updates = match (get("--update-source"), get("--update-key")) { (Some(s), Some(k)) => Some(Updates { source: fs::read_to_string(s)?, key: fs::read_to_string(k)? }), (None, None) => None, _ => return Err("--update-source and --update-key belong together".into()) };
    let programs: Vec<String> = args.windows(2).filter(|w| w[0] == "--program").map(|w| w[1].clone()).collect();
    let cpio = initrd(&root, &tree, &mods, &amros, now, if board { "sbc" } else { "vm" }, &root.file_name().unwrap_or_default().to_string_lossy(), updates.as_ref(), &programs)?;
    let (k, i) = std::thread::scope(|s| { let k = s.spawn(|| squeeze(&kernel).map_err(|e| e.to_string())); let i = squeeze(&cpio); (k.join(), i) });
    let mut packed = (kernel.len() as u64).to_le_bytes().to_vec();
    packed.extend(k.map_err(|_| "compression failed")??);
    let ird = i?;
    let esp = boot_volume(&[("EFI/BOOT/BOOTAA64.EFI", &loader), ("amr/kernel.zst", &packed), ("amr/initrd.zst", &ird), ("amr/cmdline.txt", cmdline.as_bytes()), ("amr/build.txt", now.to_string().as_bytes())])?;

    // Boards keep their boot firmware in the first 16 MB, so partitions start after it there.
    let first = if board { 32768 } else { 2048u64 };
    let data = first + esp.len() as u64 / 512;
    let end = data + 4096; // a blank 2 MB that the first start grows over the whole disk
    let sectors = end + 2048;
    let parts = [
        gptlite::Part { kind: gptlite::ESP, guid: guid()?, first, last: data - 1, attrs: 0, name: "amr-boot".into() },
        gptlite::Part { kind: gptlite::BASIC, guid: guid()?, first: data, last: end - 1, attrs: 0, name: gptlite::DATA_NAME.into() },
    ];
    let (head, tail) = gptlite::build(sectors, guid()?, &parts);
    let mut img = vec![0u8; (sectors * 512) as usize];
    img[..head.len()].copy_from_slice(&head);
    img[(first * 512) as usize..][..esp.len()].copy_from_slice(&esp);
    let n = img.len();
    img[n - tail.len()..].copy_from_slice(&tail);
    fs::write(&out, &img)?;

    let mb = |n: usize| n as f64 / 1048576.0;
    println!("boot program {:.2} MB\nkernel       {:.2} MB (unpacked {:.1})\ninitrd       {:.2} MB (unpacked {:.1}: userland and desktop {:.2}, {} drivers)\nimage        {:.2} MB  {out}",
        mb(loader.len()), mb(packed.len()), mb(kernel.len()), mb(ird.len()), mb(cpio.len()), mb(amros.len()), mods.len(), mb(n));
    Ok(())
}
