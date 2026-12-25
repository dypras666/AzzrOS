//! UEFI boot program: unpacks the kernel, hands it the initrd and its options, and starts it.
#![no_std]
#![no_main]
extern crate alloc;

use alloc::{format, string::String, vec::Vec};
use core::ffi::c_void;
use uefi::boot::{self, LoadImageSource};
use uefi::boot::ScopedProtocol;
use uefi::proto::device_path::{DevicePath, DeviceSubType, DeviceType};
use uefi::proto::loaded_image::LoadedImage;
use uefi::proto::media::file::{File, FileAttribute, FileMode};
use uefi::proto::media::fs::SimpleFileSystem;
use uefi::{cstr16, entry, guid, println, CStr16, CString16, Guid, Status};

/// The protocol through which Linux asks for its initrd.
#[repr(C)]
struct InitrdFile {
    load: unsafe extern "efiapi" fn(*mut InitrdFile, *const c_void, u8, *mut usize, *mut c_void) -> Status,
    data: *const u8,
    len: usize,
}
const LOAD_FILE2: Guid = guid!("4006c0c1-fcb3-403e-996d-4a6c8724e06d");
const DEVICE_PATH: Guid = guid!("09576e91-6d3f-11d2-8e39-00a0c969723b");

/// Vendor media path LINUX_EFI_INITRD_MEDIA_GUID (5568e427-68fc-4f3d-ac74-ca555231cc68), then the end marker.
#[repr(C, align(8))]
struct PathBytes([u8; 24]);
static INITRD_PATH: PathBytes = PathBytes([4, 3, 20, 0, 0x27, 0xe4, 0x68, 0x55, 0xfc, 0x68, 0x3d, 0x4f, 0xac, 0x74, 0xca, 0x55, 0x52, 0x31, 0xcc, 0x68, 0x7f, 0xff, 4, 0]);

unsafe extern "efiapi" fn load_initrd(this: *mut InitrdFile, _path: *const c_void, boot_policy: u8, size: *mut usize, buf: *mut c_void) -> Status {
    if this.is_null() || size.is_null() { return Status::INVALID_PARAMETER }
    if boot_policy != 0 { return Status::UNSUPPORTED }
    let (me, room) = (&*this, *size);
    *size = me.len;
    if buf.is_null() || room < me.len { return Status::BUFFER_TOO_SMALL }
    core::ptr::copy_nonoverlapping(me.data, buf.cast(), me.len);
    Status::SUCCESS
}

fn read(name: &CStr16) -> Result<Vec<u8>, String> {
    let fs = boot::get_image_file_system(boot::image_handle()).map_err(|e| format!("boot disk: {e}"))?;
    uefi::fs::FileSystem::new(fs).read(name).map_err(|e| format!("{name}: {e}"))
}

/// The file starts with the unpacked size, 8 bytes little-endian.
fn unpack(f: &[u8]) -> Result<Vec<u8>, String> {
    let (n, z) = f.split_at_checked(8).ok_or("kernel file is too short")?;
    let n = u64::from_le_bytes([n[0], n[1], n[2], n[3], n[4], n[5], n[6], n[7]]) as usize;
    if n > 512 << 20 { return Err("kernel size is not believable".into()) }
    let mut out = Vec::with_capacity(n);
    ruzstd::decoding::FrameDecoder::new().decode_all_to_vec(z, &mut out).map_err(|e| format!("kernel is damaged: {e}"))?;
    if out.len() == n { Ok(out) } else { Err("kernel is incomplete".into()) }
}

/// The FAT volume on the disk we were started from, other than our own, that holds updated kernels.
fn data_volume() -> Option<ScopedProtocol<SimpleFileSystem>> {
    let ours = boot::open_protocol_exclusive::<LoadedImage>(boot::image_handle()).ok()?.device()?;
    // Everything in the device path before the partition: the same for all partitions of a disk.
    let disk = |h| -> Option<Vec<u8>> {
        let p = boot::open_protocol_exclusive::<DevicePath>(h).ok()?;
        let mut v = Vec::new();
        for n in p.node_iter() {
            if n.full_type() == (DeviceType::MEDIA, DeviceSubType::MEDIA_HARD_DRIVE) { return Some(v) }
            v.extend([n.device_type().0, n.sub_type().0]);
            v.extend(n.data());
        }
        None
    };
    let home = disk(ours)?;
    boot::find_handles::<SimpleFileSystem>().ok()?.into_iter().filter(|h| *h != ours && disk(*h).as_ref() == Some(&home)).find_map(|h| {
        let mut fs = boot::open_protocol_exclusive::<SimpleFileSystem>(h).ok()?;
        fs.open_volume().ok()?.open(STATE, FileMode::Read, FileAttribute::empty()).ok()?;
        Some(fs)
    })
}

const STATE: &CStr16 = cstr16!("\\boot\\state");
/// Length of each of the two lines in the state file; see crates/os/src/kernel.rs.
const LINE: usize = 128;

fn crc32(d: &[u8]) -> u32 {
    let mut t = [0u32; 256];
    for (i, e) in t.iter_mut().enumerate() { *e = (0..8).fold(i as u32, |c, _| if c & 1 == 1 { c >> 1 ^ 0xedb88320 } else { c >> 1 }) }
    !d.iter().fold(!0, |c, b| c >> 8 ^ t[(c as u8 ^ b) as usize])
}

/// The updated kernel and its drivers, if there is one that works or has not been tried yet.
fn update(mut fs: ScopedProtocol<SimpleFileSystem>) -> Result<Option<(Vec<u8>, Vec<u8>)>, String> {
    let mut root = fs.open_volume().map_err(|e| format!("data partition: {e}"))?;
    let mut f = root.open(STATE, FileMode::ReadWrite, FileAttribute::empty()).map_err(|e| format!("state: {e}"))?.into_regular_file().ok_or("state is not a file")?;
    let mut raw = [0u8; 2 * LINE];
    if f.read(&mut raw).map_err(|e| format!("state: {e}"))? != raw.len() { return Err("state is damaged".into()) }
    let text = core::str::from_utf8(&raw).map_err(|_| "state is damaged")?;
    // Overwrites four letters in place; must have reached the disk before the kernel is started.
    let mut mark = |m: &[u8; 4]| -> Result<(), String> { f.set_position(0).map_err(|e| format!("state: {e}"))?; f.write(m).map_err(|e| format!("state: {:?}", e.status()))?; f.flush().map_err(|e| format!("state: {e}")) };
    let mut load = |line: &str| -> Result<(Vec<u8>, Vec<u8>), String> {
        let w: Vec<&str> = line.split_whitespace().collect();
        let [_, name, a, b, c, d] = w[..] else { return Err("state is damaged".into()) };
        let mut get = |kind: &str, len: &str, sum: &str| -> Result<Vec<u8>, String> {
            let (len, sum) = (len.parse::<usize>().ok().filter(|n| *n < 512 << 20).ok_or("state is damaged")?, u32::from_str_radix(sum, 16).map_err(|_| "state is damaged")?);
            let p = CString16::try_from(format!("\\boot\\{kind}-{name}").as_str()).map_err(|_| "state is damaged")?;
            let mut f = root.open(&p, FileMode::Read, FileAttribute::empty()).map_err(|e| format!("{p}: {e}"))?.into_regular_file().ok_or("not a file")?;
            let mut v = alloc::vec![0u8; len];
            let mut n = 0;
            while n < len { match f.read(&mut v[n..]).map_err(|e| format!("{p}: {:?}", e.status()))? { 0 => break, k => n += k } }
            if n == len && crc32(&v) == sum { Ok(v) } else { Err(format!("{p} is damaged")) }
        };
        let (k, d) = (get("kernel", a, b)?, get("drivers", c, d)?);
        println!("kernel {name}");
        Ok((unpack(&k)?, d))
    };
    let (first, second) = text.split_at(LINE);
    match &first[..4] {
        "good" => match load(first) { Ok(k) => return Ok(Some(k)), Err(e) => { println!("{e}"); mark(b"bad ")? } },
        "new " => match load(first) { Ok(k) => { mark(b"try ")?; return Ok(Some(k)) } Err(e) => { println!("{e}"); mark(b"bad ")? } },
        // Started last time, and never reported back.
        "try " => { println!("The new kernel did not work; using the previous one."); mark(b"bad ")? }
        _ => {}
    }
    if second.starts_with("good") { load(second).map(Some) } else { Ok(None) }
}

fn start() -> Result<(), String> {
    let mut initrd = read(cstr16!("\\amr\\initrd.zst"))?;
    let mut updated = None;
    if let Some(d) = data_volume() { match update(d) { Ok(u) => updated = u, Err(e) => println!("Updated kernel not used: {e}") } }
    let kernel = match updated {
        // Its drivers follow our own archive, whose files they replace.
        Some((kernel, drivers)) => { while initrd.len() % 4 != 0 { initrd.push(0) } initrd.extend(drivers); kernel }
        None => unpack(&read(cstr16!("\\amr\\kernel.zst"))?)?,
    };
    let initrd = initrd.leak();
    let options = String::from_utf8(read(cstr16!("\\amr\\cmdline.txt"))?).map_err(|_| "cmdline.txt is not text")?;
    let options = CString16::try_from(options.trim()).map_err(|_| "cmdline.txt has unusual characters")?;

    let image = boot::load_image(boot::image_handle(), LoadImageSource::FromBuffer { buffer: &kernel, file_path: None }).map_err(|e| format!("kernel not accepted: {e}"))?;
    drop(kernel);
    {
        let mut li = boot::open_protocol_exclusive::<LoadedImage>(image).map_err(|e| format!("kernel image: {e}"))?;
        // Leaked, because the kernel reads it after we have handed over.
        let o = alloc::boxed::Box::leak(alloc::boxed::Box::new(options));
        unsafe { li.set_load_options(o.as_ptr().cast(), o.num_bytes() as u32) };
    }
    let file = alloc::boxed::Box::leak(alloc::boxed::Box::new(InitrdFile { load: load_initrd, data: initrd.as_ptr(), len: initrd.len() }));
    unsafe {
        let h = boot::install_protocol_interface(None, &DEVICE_PATH, (&raw const INITRD_PATH).cast()).map_err(|e| format!("initrd: {e}"))?;
        boot::install_protocol_interface(Some(h), &LOAD_FILE2, (file as *const InitrdFile).cast()).map_err(|e| format!("initrd: {e}"))?;
    }
    boot::start_image(image).map_err(|e| format!("kernel came back: {e}"))
}

#[entry]
fn main() -> Status {
    if uefi::helpers::init().is_err() { return Status::ABORTED }
    println!("amrbianos");
    if let Err(e) = start() {
        println!("Cannot start: {e}");
        boot::stall(core::time::Duration::from_secs(15));
    }
    Status::LOAD_ERROR
}
