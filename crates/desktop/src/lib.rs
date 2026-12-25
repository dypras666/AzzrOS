// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! The SigerOS desktop: a software compositor, a window manager and its built-in applications.
pub mod app;
pub mod apps;
pub mod field;
pub mod gate;
pub use kit::gfx;
pub mod icons;
pub mod job;
pub mod keys;
pub mod known;
pub mod lang;
use kit::png;
pub mod programs;
#[cfg(target_os = "linux")]
pub mod linux;
pub mod mirror;
pub mod sharing;
pub mod siger;
pub mod saver;
pub mod splash;
pub mod wallpaper;
pub mod wire;
pub mod wm;
