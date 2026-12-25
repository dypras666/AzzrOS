// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! UEFI boot program: unpacks the kernel, hands it the initrd and its options, and starts it.
#![no_std]
#![no_main]
extern crate alloc;

mod splash;

use alloc::{format, string::String, vec, vec::Vec};
use bootstate::{Mark, Slot, Sum, LINE};
use core::{ffi::c_void, time::Duration};
use uefi::boot::{self, LoadImageSource};
use uefi::boot::ScopedProtocol;
use uefi::proto::device_path::{DevicePath, DeviceSubType, DeviceType};
use uefi::proto::loaded_image::LoadedImage;
use uefi::proto::console::text::Key;
use uefi::proto::media::file::{Directory, File, FileAttribute, FileMode, RegularFile};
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

/// What to start besides the image's own files, which stand in for anything absent.
struct Choice { kernel: Option<Vec<u8>>, drivers: Vec<u8>, system: Vec<u8>, how: &'static str }
impl Choice { fn builtin() -> Self { Choice { kernel: None, drivers: vec![], system: vec![], how: "builtin" } } }

/// Updates on the data partition, and the file that says which of them to use.
struct Updates { root: Directory, file: RegularFile, slots: [Option<Slot>; 2] }

impl Updates {
    fn open(fs: &mut SimpleFileSystem) -> Result<Self, String> {
        let mut root = fs.open_volume().map_err(|e| format!("data partition: {e}"))?;
        let mut file = root.open(STATE, FileMode::ReadWrite, FileAttribute::empty()).map_err(|e| format!("state: {e}"))?.into_regular_file().ok_or("state is not a file")?;
        let mut raw = [0u8; 2 * LINE];
        let n = file.read(&mut raw).map_err(|e| format!("state: {e}"))?;
        Ok(Updates { root, file, slots: Slot::both(&raw[..n]) })
    }
    /// Overwrites four letters in place. Has to be on the disk before the kernel is started.
    fn mark(&mut self, i: usize, m: Mark) -> Result<(), String> {
        self.file.set_position((i * LINE) as u64).map_err(|e| format!("state: {e}"))?;
        self.file.write(m.text().as_bytes()).map_err(|e| format!("state: {:?}", e.status()))?;
        self.file.flush().map_err(|e| format!("state: {e}"))
    }
    fn get(&mut self, name: &str, want: Sum) -> Result<Vec<u8>, String> {
        if want.len > 512 << 20 { return Err(format!("{name}: size is not believable")) }
        let p = CString16::try_from(format!("\\boot\\{name}").as_str()).map_err(|_| "unusual file name")?;
        let mut f = self.root.open(&p, FileMode::Read, FileAttribute::empty()).map_err(|e| format!("{name}: {e}"))?.into_regular_file().ok_or("not a file")?;
        let mut v = vec![0u8; want.len];
        let mut n = 0;
        while n < v.len() { match f.read(&mut v[n..]).map_err(|e| format!("{name}: {:?}", e.status()))? { 0 => break, k => n += k } }
        if n == want.len && Sum::of(&v) == want { Ok(v) } else { Err(format!("{name} is damaged")) }
    }
    /// `image`: when the image itself was built. A system update older than that has been overtaken by it.
    fn load(&mut self, i: usize, image: u64, how: &'static str) -> Result<Choice, String> {
        let s = self.slots[i].clone().ok_or("nothing there")?;
        let mut c = Choice { how, ..Choice::builtin() };
        if let Some(k) = &s.kernel {
            let [a, b] = k.files();
            c.kernel = Some(unpack(&self.get(&a, k.kernel)?)?);
            c.drivers = self.get(&b, k.drivers)?;
        }
        if let Some(y) = s.system.as_ref().filter(|y| y.build > image) { c.system = self.get(&y.file(), y.sum)? }
        Ok(c)
    }
    /// The newest one that works or has not been tried, then the one before it, then the image.
    fn choose(&mut self, image: u64) -> Choice {
        let mark = self.slots[0].as_ref().map(|s| s.mark);
        let first = match mark {
            Some(Mark::Good) => Some(self.load(0, image, "updated")),
            // Without the mark a failure would go unnoticed, so then it is not started at all.
            Some(Mark::New) => Some(self.load(0, image, "trial").and_then(|c| self.mark(0, Mark::Try).map(|_| c))),
            Some(Mark::Try) => Some(Err("The update did not work; going back to the previous version.".into())),
            _ => None,
        };
        match first {
            Some(Ok(c)) => return c,
            Some(Err(e)) => { println!("{e}"); if let Err(e) = self.mark(0, Mark::Bad) { println!("{e}") } }
            None => {}
        }
        self.previous(image)
    }
    fn previous(&mut self, image: u64) -> Choice {
        if self.slots[1].as_ref().is_none_or(|s| s.mark != Mark::Good) { return Choice::builtin() }
        self.load(1, image, "previous").unwrap_or_else(|e| { println!("{e}"); Choice::builtin() })
    }
    /// A key pressed while starting brings this up, for an update that starts but cannot be used.
    fn ask(&self) -> u8 {
        let name = |i: usize| self.slots[i].as_ref().map_or("none".into(), |s| format!("{}, kernel {}{}", s.system.as_ref().map_or("built-in system".into(), |y| format!("system {}", y.version)),
            s.kernel.as_ref().map_or("built in", |k| &k.release), if s.mark == Mark::Bad { " (failed)" } else { "" }));
        splash::hide();
        println!("SigerOS\n\n  1  Installed: {}\n  2  Previous:  {}\n  3  Built into the image\n\nPress a number. Starting normally in 30 seconds.", name(0), name(1));
        for _ in 0..600 {
            if let Some(k @ '1'..='3') = key() { return k as u8 - b'0' }
            boot::stall(Duration::from_millis(50));
        }
        1
    }
}

fn key() -> Option<char> { match uefi::system::with_stdin(|i| i.read_key()) { Ok(Some(Key::Printable(c))) => Some(c.into()), Ok(Some(Key::Special(_))) => Some('\0'), _ => None } }

/// Half a second to press something. Only computers with an update installed spend it: others have nothing to choose.
fn pressed() -> bool {
    splash::note("Press a key to choose another version");
    let k = (0..25).any(|_| { let k = key().is_some(); if !k { boot::stall(Duration::from_millis(20)) } k });
    splash::note("");
    k
}

fn choose(image: u64) -> Choice {
    let Some(mut fs) = data_volume() else { return Choice::builtin() };
    let mut u = match Updates::open(&mut fs) { Ok(u) => u, Err(e) => { println!("Updates are not used: {e}"); return Choice::builtin() } };
    if u.slots == [None, None] { return Choice::builtin() }
    match if pressed() { let n = u.ask(); splash::show(0.1); n } else { 1 } { 2 => u.previous(image), 3 => Choice::builtin(), _ => u.choose(image) }
}

/// Never start this one again by itself.
fn reject(how: &str) {
    let i = match how { "updated" | "trial" => 0, "previous" => 1, _ => return };
    if let Some(mut fs) = data_volume() { if let Err(e) = Updates::open(&mut fs).and_then(|mut u| u.mark(i, Mark::Bad)) { println!("{e}") } }
}

/// Only returns when the kernel was not started.
fn launch(c: Choice, image: u64) -> Result<(), String> {
    let mut initrd = read(cstr16!("\\amr\\initrd.zst"))?;
    splash::progress(0.25);
    // The kernel unpacks these in order, and files in a later one replace those before.
    for part in [&c.drivers, &c.system] { while initrd.len() % 4 != 0 { initrd.push(0) } initrd.extend(part) }
    let initrd = initrd.leak();
    let kernel = match c.kernel { Some(k) => k, None => unpack(&read(cstr16!("\\amr\\kernel.zst"))?)? };
    splash::progress(0.6);
    let options = String::from_utf8(read(cstr16!("\\amr\\cmdline.txt"))?).map_err(|_| "cmdline.txt is not text")?;
    // While an update is on trial a fault in the kernel has to end in a restart, which goes back to the previous one.
    let options = format!("{} amr.image={image} amr.boot={}{}", options.trim(), c.how, if c.how == "trial" { " panic=10 oops=panic" } else { "" });
    let options = CString16::try_from(options.as_str()).map_err(|_| "cmdline.txt has unusual characters")?;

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
    splash::progress(0.75);
    boot::start_image(image).map_err(|e| format!("kernel came back: {e}"))
}

fn start() -> Result<(), String> {
    let image = read(cstr16!("\\amr\\build.txt")).ok().and_then(|b| core::str::from_utf8(&b).ok()?.trim().parse().ok()).unwrap_or(0);
    let c = choose(image);
    let how = c.how;
    if how != "builtin" { splash::note(&format!("Starting the {} version", if how == "trial" { "new" } else { how })) }
    splash::progress(0.15);
    let r = launch(c, image);
    if r.is_err() && how != "builtin" {
        // Start over from a clean state: firmware may keep parts of what was handed to the kernel.
        reject(how);
        if let Err(e) = &r { println!("{e}") }
        boot::stall(Duration::from_secs(3));
        uefi::runtime::reset(uefi::runtime::ResetType::COLD, Status::ABORTED, None);
    }
    r
}

#[entry]
fn main() -> Status {
    if uefi::helpers::init().is_err() { return Status::ABORTED }
    splash::show(0.05);
    if let Err(e) = start() {
        println!("Cannot start: {e}");
        boot::stall(Duration::from_secs(15));
    }
    Status::LOAD_ERROR
}
