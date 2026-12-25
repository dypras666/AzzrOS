// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! Finds the data partition, prepares it on the first start, and mounts it.
use std::ffi::CString;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::os::fd::AsRawFd;
use std::path::PathBuf;

pub fn mount(src: &str, dst: &str, kind: &str, flags: libc::c_ulong, data: &str) -> io::Result<()> {
    let c = |s: &str| CString::new(s).map_err(io::Error::other);
    let (s, d, k, o) = (c(src)?, c(dst)?, c(kind)?, c(data)?);
    if unsafe { libc::mount(s.as_ptr(), d.as_ptr(), k.as_ptr(), flags, o.as_ptr().cast()) } != 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

fn number(p: PathBuf) -> io::Result<u64> { fs::read_to_string(p)?.trim().parse().map_err(io::Error::other) }

/// The device name of the partition called amr-data, e.g. "vda2".
fn find() -> Option<String> {
    fs::read_dir("/sys/class/block").ok()?.flatten().find_map(|e| {
        let u = fs::read_to_string(e.path().join("uevent")).ok()?;
        u.lines().any(|l| l.strip_prefix("PARTNAME=") == Some(gptlite::DATA_NAME)).then(|| e.file_name().to_string_lossy().into_owned())
    })
}

#[repr(C)] struct BlkpgPart { start: i64, len: i64, no: i32, dev: [u8; 64], vol: [u8; 64] }
#[repr(C)] struct BlkpgArg { op: i32, flags: i32, len: i32, data: *mut BlkpgPart }

/// Stretch the partition to the end of its disk. Only ever done while it is still blank.
fn grow(part: &str) -> io::Result<()> {
    let sys = fs::canonicalize(format!("/sys/class/block/{part}"))?;
    let disk = sys.parent().and_then(|p| p.file_name()).ok_or_else(|| io::Error::other("no parent disk"))?.to_string_lossy().into_owned();
    let (start, no) = (number(sys.join("start"))?, number(sys.join("partition"))?);
    let sectors = number(PathBuf::from(format!("/sys/class/block/{disk}/size")))?;
    if number(PathBuf::from(format!("/sys/class/block/{disk}/queue/logical_block_size")))? != gptlite::SECTOR { return Err(io::Error::other("unusual sector size")) }
    let mut f = OpenOptions::new().read(true).write(true).open(format!("/dev/{disk}"))?;
    let mut head = vec![0u8; 34 * 512];
    f.read_exact(&mut head)?;
    let (guid, mut parts) = gptlite::parse(&head).ok_or_else(|| io::Error::other("partition table not understood"))?;
    let ends = parts.iter().map(|p| p.last).max().unwrap_or(0);
    let p = parts.get_mut(no as usize - 1).filter(|p| p.first == start && p.name == gptlite::DATA_NAME && p.last == ends).ok_or_else(|| io::Error::other("data partition is not the last one"))?;
    // End on a megabyte, as the start does.
    let last = (gptlite::last_usable(sectors) + 1) / 2048 * 2048 - 1;
    if last <= p.last { return Ok(()) }
    p.last = last;
    let (head, tail) = gptlite::build(sectors, guid, &parts);
    f.seek(SeekFrom::Start((sectors - 33) * 512))?;
    f.write_all(&tail)?;
    f.sync_all()?;
    f.seek(SeekFrom::Start(0))?;
    f.write_all(&head)?;
    f.sync_all()?;
    let mut b = BlkpgPart { start: start as i64 * 512, len: (last - start + 1) as i64 * 512, no: no as i32, dev: [0; 64], vol: [0; 64] };
    let mut a = BlkpgArg { op: 3, flags: 0, len: size_of::<BlkpgPart>() as i32, data: &mut b };
    if unsafe { libc::ioctl(f.as_raw_fd(), 0x1269 as _, &mut a) } != 0 { return Err(io::Error::last_os_error()) }
    Ok(())
}

fn is_blank(dev: &str) -> io::Result<bool> {
    let mut b = vec![0u8; 1 << 20];
    File::open(dev)?.read_exact(&mut b)?;
    Ok(b.iter().all(|x| *x == 0))
}

/// Mounts the data partition on /data, for root alone: nobody else is in its group. Slow card readers get a few seconds to appear.
pub fn attach() -> io::Result<()> {
    let mut part = find();
    for _ in 0..50 { if part.is_some() { break } std::thread::sleep(std::time::Duration::from_millis(100)); part = find() }
    let part = part.ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no data partition"))?;
    let dev = format!("/dev/{part}");
    if is_blank(&dev)? {
        eprintln!("disk: preparing {dev}");
        if let Err(e) = grow(&part) { eprintln!("disk: keeping the original size: {e}") }
        let f = OpenOptions::new().read(true).write(true).open(&dev)?;
        fatfs::format_volume(&f, fatfs::FormatVolumeOptions::new().volume_label(*b"SIGEROS    "))?;
        f.sync_all()?;
    }
    fs::create_dir_all("/data")?;
    mount(&dev, "/data", "vfat", libc::MS_NOATIME | libc::MS_NOSUID | libc::MS_NODEV, "iocharset=iso8859-1,utf8=1,shortname=mixed,umask=027")
}
