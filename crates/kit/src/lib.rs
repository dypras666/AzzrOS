// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! What a program needs to have a window on the SigerOS desktop: a canvas with fonts, the look of the
//! interface, and the connection to the desktop. The desktop itself is built on the first two.
//!
//! A program runs as its own process, so that nothing it does can take the desktop down with it.
//! [`proto`] describes what the two say to each other; [`client`] does the talking for a program in Rust.
pub mod client;
pub mod gfx;
pub mod lang;
pub mod png;
pub mod proto;
pub mod ui;
