//! Puts the kernel, drivers, userland and boot program together into a disk image.
use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::fs;
use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};

type Res<T> = Result<T, Box<dyn Error>>;

/// What a virtual machine or a generic UEFI computer needs.
const BASE: &[&str] = &["virtio_gpu", "virtio_blk", "virtio_net", "virtio_input", "virtio_scsi", "usbhid", "hid_generic", "nls_iso8859_1", "nls_ascii", "usb_storage", "uas", "nvme", "ahci", "rtc_pl031"];
/// Drivers that single-board computers need as well: exact names, then name fragments.
const BOARD: &[&str] = &["dw_mmc_pltfm", "sdhci_of_arasan", "sdhci_of_dwcmshc", "pwrseq_simple", "pwrseq_emmc", "dwc2", "dwc3", "dwc3_of_simple", "ehci_platform", "ohci_platform", "xhci_plat_hcd", "ahci_dwc", "phy_generic",
    "fixed", "gpio_regulator", "pwm_regulator", "fan53555", "display_connector", "simple_bridge", "dw_hdmi", "i2c_mv64xxx", "realtek", "motorcomm", "r8169", "r8152", "cdc_ether", "asix", "ax88179_178a", "smsc95xx", "lan78xx"];
const BOARD_PARTS: &[&str] = &["rockchip", "rk3", "rk8", "sun4i", "sun6i", "sun8i", "sun50i", "sunxi", "axp20x", "meson"];
/// Same families, but nothing the desktop uses.
const SKIP_DIRS: &[&str] = &["/sound/", "/media/", "/crypto/", "/iio/", "/staging/", "/wireless/", "/rtc/", "/watchdog/", "/leds/", "/hwmon/", "/power/", "/thermal/", "/nand/", "/spi/", "/can/"];

struct Tree { root: PathBuf, dep: BTreeMap<String, (PathBuf, Vec<String>)>, alias: Vec<(String, String)> }

fn norm(p: &str) -> String { p.rsplit('/').next().unwrap_or(p).trim_end_matches(".ko").replace('-', "_") }

fn read_tree(root: &Path) -> Res<Tree> {
    let mods = root.join("lib/modules");
    let root = fs::read_dir(&mods).map_err(|e| format!("{}: {e}", mods.display()))?.flatten().map(|e| e.path()).find(|p| p.join("modules.dep").exists()).ok_or("no modules.dep in the kernel package")?;
    let mut dep = BTreeMap::new();
    for l in fs::read_to_string(root.join("modules.dep"))?.lines() {
        let (path, d) = l.split_once(':').ok_or("bad modules.dep")?;
        // modules.dep lists the nearest dependency first; loading goes the other way.
        dep.insert(norm(path), (PathBuf::from(path), d.split_whitespace().rev().map(norm).collect()));
    }
    let alias = fs::read_to_string(root.join("modules.alias"))?.lines().filter_map(|l| { let mut w = l.split(' '); (w.next()? == "alias").then_some(())?; Some((w.next()?.to_string(), norm(w.next()?))) }).collect();
    Ok(Tree { root, dep, alias })
}

fn choose(t: &Tree, board: bool) -> BTreeSet<String> {
    let mut want: Vec<String> = BASE.iter().map(|s| s.to_string()).collect();
    if board {
        want.extend(BOARD.iter().map(|s| s.to_string()));
        want.extend(t.dep.iter().filter(|(n, (p, _))| BOARD_PARTS.iter().any(|x| n.contains(x)) && !SKIP_DIRS.iter().any(|d| format!("/{}", p.display()).contains(d))).map(|(n, _)| n.clone()));
    }
    let mut out = BTreeSet::new();
    for w in want {
        match t.dep.get(&w) { Some((_, d)) => { out.extend(d.iter().cloned()); out.insert(w); } None => eprintln!("note: {w} is not a module of this kernel (built in, or absent)") }
    }
    out
}

struct Cpio { out: Vec<u8>, ino: u32, mtime: u32 }
impl Cpio {
    fn add(&mut self, name: &str, mode: u32, dev: (u32, u32), data: &[u8]) {
        self.ino += 1;
        let f = [self.ino, mode, 0, 0, 1, self.mtime, data.len() as u32, 0, 0, dev.0, dev.1, name.len() as u32 + 1, 0];
        self.out.extend(b"070701");
        for v in f { self.out.extend(format!("{v:08X}").bytes()) }
        self.out.extend(name.bytes());
        self.out.push(0);
        self.pad();
        self.out.extend(data);
        self.pad();
    }
    fn pad(&mut self) { while self.out.len() % 4 != 0 { self.out.push(0) } }
}

fn initrd(t: &Tree, mods: &BTreeSet<String>, amros: &[u8], now: u64) -> Res<Vec<u8>> {
    let mut c = Cpio { out: vec![], ino: 0, mtime: now as u32 };
    for d in ["bin", "dev", "etc", "home", "data", "lib", "lib/modules", "proc", "run", "sys", "tmp"] { c.add(d, 0o40755, (0, 0), b"") }
    // Without a console node the kernel gives PID 1 no way to report anything.
    c.add("dev/console", 0o20600, (5, 1), b"");
    c.add("dev/null", 0o20666, (1, 3), b"");
    c.add("bin/amros", 0o100755, (0, 0), amros);
    c.add("init", 0o120777, (0, 0), b"/bin/amros");
    c.add("etc/build-time", 0o100644, (0, 0), format!("{now}\n").as_bytes());
    c.add("etc/os-release", 0o100644, (0, 0), format!("NAME=amrbianos\nID=amrbianos\nVERSION_ID={}\n", env!("CARGO_PKG_VERSION")).as_bytes());
    let (mut dep, mut alias) = (String::new(), String::new());
    for m in mods {
        let (p, d) = &t.dep[m];
        c.add(&format!("lib/modules/{m}.ko"), 0o100644, (0, 0), &fs::read(t.root.join(p))?);
        dep += &format!("{m}{}\n", d.iter().map(|x| format!(" {x}")).collect::<String>());
    }
    for (p, m) in &t.alias { if mods.contains(m) { alias += &format!("{p} {m}\n") } }
    c.add("lib/modules/dep", 0o100644, (0, 0), dep.as_bytes());
    c.add("lib/modules/alias", 0o100644, (0, 0), alias.as_bytes());
    c.add("TRAILER!!!", 0, (0, 0), b"");
    Ok(c.out)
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
    // Some room is left for replacing the kernel later.
    let mut img = Cursor::new(vec![0u8; ((size + size / 8 + (3 << 20)) >> 20) << 20]);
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

fn main() -> Res<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let get = |k: &str| args.iter().position(|a| a == k).and_then(|i| args.get(i + 1)).cloned();
    let need = |k: &str| get(k).ok_or(format!("missing {k}"));
    let (kdir, out) = (PathBuf::from(need("--kernel")?), need("--out")?);
    let board = match get("--profile").as_deref() { None | Some("vm") => false, Some("sbc") => true, Some(p) => return Err(format!("unknown profile {p}").into()) };
    let cmdline = get("--cmdline").unwrap_or_else(|| "quiet loglevel=3 console=tty0 vt.global_cursor_default=0 panic=10".into());
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_secs();

    let tree = read_tree(&kdir)?;
    let mods = choose(&tree, board);
    let vmlinuz = fs::read_dir(kdir.join("boot"))?.flatten().map(|e| e.path()).find(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("vmlinuz-"))).ok_or("no vmlinuz in the kernel package")?;
    let kernel = fs::read(vmlinuz)?;
    let (amros, loader) = (fs::read(need("--amros")?)?, fs::read(need("--loader")?)?);
    let cpio = initrd(&tree, &mods, &amros, now)?;
    let (k, i) = std::thread::scope(|s| { let k = s.spawn(|| squeeze(&kernel).map_err(|e| e.to_string())); let i = squeeze(&cpio); (k.join(), i) });
    let mut packed = (kernel.len() as u64).to_le_bytes().to_vec();
    packed.extend(k.map_err(|_| "compression failed")??);
    let ird = i?;
    let esp = boot_volume(&[("EFI/BOOT/BOOTAA64.EFI", &loader), ("amr/kernel.zst", &packed), ("amr/initrd.zst", &ird), ("amr/cmdline.txt", cmdline.as_bytes())])?;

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
