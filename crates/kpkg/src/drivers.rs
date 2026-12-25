// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! Which drivers an image carries, and the archive they travel in.
use std::collections::{BTreeMap, BTreeSet};

/// What a virtual machine or a generic UEFI computer needs.
const BASE: &[&str] = &["virtio_gpu", "virtio_blk", "virtio_net", "virtio_input", "virtio_scsi", "usbhid", "hid_generic", "nls_iso8859_1", "nls_ascii", "usb_storage", "uas", "nvme", "ahci", "rtc_pl031",
    // Windows file sharing in both directions, and the ciphers it asks for by name.
    "cifs", "ksmbd", "cmac", "ccm", "gcm", "ghash_generic", "ghash_ce", "nls_utf8"];
/// Drivers that single-board computers need as well: exact names, then name fragments.
const BOARD: &[&str] = &["dw_mmc_pltfm", "sdhci_of_arasan", "sdhci_of_dwcmshc", "pwrseq_simple", "pwrseq_emmc", "dwc2", "dwc3", "dwc3_of_simple", "ehci_platform", "ohci_platform", "xhci_plat_hcd", "ahci_dwc", "phy_generic",
    "fixed", "gpio_regulator", "pwm_regulator", "fan53555", "display_connector", "simple_bridge", "dw_hdmi", "i2c_mv64xxx", "realtek", "motorcomm", "r8169", "r8152", "cdc_ether", "asix", "ax88179_178a", "smsc95xx", "lan78xx"];
const BOARD_PARTS: &[&str] = &["rockchip", "rk3", "rk8", "sun4i", "sun6i", "sun8i", "sun50i", "sunxi", "axp20x", "meson"];
/// Same families, but nothing the desktop uses.
const SKIP_DIRS: &[&str] = &["/sound/", "/media/", "/crypto/", "/iio/", "/staging/", "/wireless/", "/rtc/", "/watchdog/", "/leds/", "/hwmon/", "/power/", "/thermal/", "/nand/", "/spi/", "/can/"];

pub struct Tree { pub dep: BTreeMap<String, (String, Vec<String>)>, alias: Vec<(String, String)> }

pub fn norm(p: &str) -> String { p.rsplit('/').next().unwrap_or(p).trim_end_matches(".ko").replace('-', "_") }

impl Tree {
    /// From the text of modules.dep and modules.alias.
    pub fn parse(dep: &str, alias: &str) -> Option<Tree> {
        // modules.dep lists the nearest dependency first; loading goes the other way.
        let dep = dep.lines().map(|l| { let (p, d) = l.split_once(':')?; Some((norm(p), (p.to_string(), d.split_whitespace().rev().map(norm).collect()))) }).collect::<Option<_>>()?;
        let alias = alias.lines().filter_map(|l| { let mut w = l.split(' '); (w.next()? == "alias").then_some(())?; Some((w.next()?.to_string(), norm(w.next()?))) }).collect();
        Some(Tree { dep, alias })
    }
    /// Chosen drivers with everything they need, and the names this kernel does not have as modules.
    pub fn choose(&self, board: bool) -> (BTreeSet<String>, Vec<String>) {
        let (mut out, mut missing) = (BTreeSet::new(), vec![]);
        for w in BASE.iter().chain(if board { BOARD } else { &[] }).map(|s| s.to_string()).chain(self.dep.iter().filter(|(_, (p, _))| board && fits_board(p)).map(|(n, _)| n.clone())) {
            match self.dep.get(&w) { Some((_, d)) => { out.extend(d.iter().cloned()); out.insert(w); } None => missing.push(w) }
        }
        (out, missing)
    }
    /// Add the drivers and the two lists the system loads them by.
    pub fn pack(&self, mods: &BTreeSet<String>, c: &mut Cpio, mut read: impl FnMut(&str) -> Result<Vec<u8>, String>) -> Result<(), String> {
        let (mut dep, mut alias) = (String::new(), String::new());
        for m in mods {
            let (p, d) = self.dep.get(m).ok_or_else(|| format!("driver {m} is missing"))?;
            c.add(&format!("lib/modules/{m}.ko"), 0o100644, (0, 0), &read(p)?);
            dep += &format!("{m}{}\n", d.iter().map(|x| format!(" {x}")).collect::<String>());
        }
        for (p, m) in &self.alias { if mods.contains(m) { alias += &format!("{p} {m}\n") } }
        c.add("lib/modules/dep", 0o100644, (0, 0), dep.as_bytes());
        c.add("lib/modules/alias", 0o100644, (0, 0), alias.as_bytes());
        Ok(())
    }
}

fn fits_board(path: &str) -> bool { let n = norm(path); BOARD_PARTS.iter().any(|x| n.contains(x)) && !SKIP_DIRS.iter().any(|d| format!("/{path}").contains(d)) }
/// A guess, made before the dependency list is known, at whether a driver will be needed.
pub fn likely(path: &str, board: bool, have: &BTreeSet<String>) -> bool {
    let n = norm(path);
    have.contains(&n) || BASE.contains(&n.as_str()) || (board && (BOARD.contains(&n.as_str()) || fits_board(path)))
}

/// The archive format the kernel unpacks at start.
pub struct Cpio { out: Vec<u8>, ino: u32, mtime: u32 }
impl Cpio {
    pub fn new(mtime: u32) -> Self { Cpio { out: vec![], ino: 0, mtime } }
    pub fn finish(mut self) -> Vec<u8> { self.add("TRAILER!!!", 0, (0, 0), b""); self.out }
    pub fn add(&mut self, name: &str, mode: u32, dev: (u32, u32), data: &[u8]) {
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
