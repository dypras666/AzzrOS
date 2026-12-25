// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! The RDP library compresses smart card certificates with the C zlib. This client never offers smart
//! cards, and the C library would need a cross-compiler with a libc. So every call here just fails.
#![allow(non_camel_case_types, non_snake_case, non_upper_case_globals)]
use std::ffi::{c_char, c_int, c_uint, c_ulong, c_void};

pub type uInt = c_uint;
pub type uLong = c_ulong;
pub type Bytef = u8;
pub type z_streamp = *mut z_stream;
pub type alloc_func = extern "C" fn(*mut c_void, uInt, uInt) -> *mut c_void;
pub type free_func = extern "C" fn(*mut c_void, *mut c_void);
pub enum internal_state {}

#[repr(C)]
pub struct z_stream {
    pub next_in: *mut u8, pub avail_in: uInt, pub total_in: uLong, pub next_out: *mut u8, pub avail_out: uInt, pub total_out: uLong,
    pub msg: *mut c_char, pub state: *mut internal_state, pub zalloc: alloc_func, pub zfree: free_func, pub opaque: *mut c_void,
    pub data_type: c_int, pub adler: uLong, pub reserved: uLong,
}

pub const Z_NO_FLUSH: c_int = 0; pub const Z_PARTIAL_FLUSH: c_int = 1; pub const Z_SYNC_FLUSH: c_int = 2; pub const Z_FULL_FLUSH: c_int = 3;
pub const Z_FINISH: c_int = 4; pub const Z_BLOCK: c_int = 5;
pub const Z_OK: c_int = 0; pub const Z_STREAM_END: c_int = 1; pub const Z_NEED_DICT: c_int = 2; pub const Z_STREAM_ERROR: c_int = -2;
pub const Z_DATA_ERROR: c_int = -3; pub const Z_MEM_ERROR: c_int = -4; pub const Z_BUF_ERROR: c_int = -5;
pub const Z_DEFAULT_STRATEGY: c_int = 0; pub const Z_DEFLATED: c_int = 8;

macro_rules! fails { ($($name:ident($($t:ty),*);)*) => { $(pub unsafe extern "C" fn $name($(_: $t),*) -> c_int { Z_STREAM_ERROR })* } }
fails! {
    deflate(z_streamp, c_int);
    deflateEnd(z_streamp);
    deflateReset(z_streamp);
    deflateParams(z_streamp, c_int, c_int);
    deflateSetDictionary(z_streamp, *const Bytef, uInt);
    deflateInit2_(z_streamp, c_int, c_int, c_int, c_int, c_int, *const c_char, c_int);
    inflate(z_streamp, c_int);
    inflateEnd(z_streamp);
    inflateReset(z_streamp);
    inflateReset2(z_streamp, c_int);
    inflateSetDictionary(z_streamp, *const Bytef, uInt);
    inflateInit2_(z_streamp, c_int, *const c_char, c_int);
}
pub extern "C" fn zlibVersion() -> *const c_char { c"1.3.1".as_ptr() }
