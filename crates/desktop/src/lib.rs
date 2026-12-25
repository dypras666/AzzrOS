//! The amrbianos desktop: a software compositor, a window manager and its built-in applications.
pub mod app;
pub mod apps;
pub mod field;
pub mod gate;
pub mod gfx;
pub mod icons;
pub mod lang;
#[cfg(target_os = "linux")]
pub mod linux;
pub mod sharing;
pub mod wallpaper;
pub mod wm;
