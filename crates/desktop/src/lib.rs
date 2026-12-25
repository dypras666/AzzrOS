//! The AzzrOS desktop: a software compositor, a window manager and its built-in applications.
pub mod app;
pub mod apps;
pub use kit::gfx;
pub mod icons;
pub mod lang;
mod png;
pub mod programs;
#[cfg(target_os = "linux")]
pub mod linux;
pub mod wallpaper;
pub mod wm;
