//! UEFI boot program: unpacks the kernel, hands it the initrd and its options, and starts it.
#![no_std]
#![no_main]
extern crate alloc;

use alloc::{format, string::String, vec::Vec};
use core::ffi::c_void;
use uefi::boot::{self, LoadImageSource};
use uefi::proto::loaded_image::LoadedImage;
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

fn start() -> Result<(), String> {
    let kernel = unpack(&read(cstr16!("\\amr\\kernel.zst"))?)?;
    let initrd = read(cstr16!("\\amr\\initrd.zst"))?.leak();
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
