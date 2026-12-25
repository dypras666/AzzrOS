// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! The start-up picture: the name, and a siger whose points light up while the system is loaded.
//! On a computer without a graphical screen there is only the name, as text.
use alloc::vec::Vec;
use brand::Splash;
use core::cell::RefCell;
use uefi::boot::{self, OpenProtocolAttributes, OpenProtocolParams, ScopedProtocol};
use uefi::proto::console::gop::{BltOp, BltPixel, BltRegion, GraphicsOutput};
use uefi::{print, println, system};

struct Screen { gop: ScopedProtocol<GraphicsOutput>, splash: Splash }

struct Shared(RefCell<Option<Screen>>);
// Safe: only one processor runs, and nothing interrupts this program to run other parts of it.
unsafe impl Sync for Shared {}
static SCREEN: Shared = Shared(RefCell::new(None));

impl Screen {
    fn open() -> Option<Self> {
        let handle = boot::get_handle_for_protocol::<GraphicsOutput>().ok()?;
        let ask = OpenProtocolParams { handle, agent: boot::image_handle(), controller: None };
        // Not opened exclusively, for then the firmware could no longer show text on it.
        let gop = unsafe { boot::open_protocol::<GraphicsOutput>(ask, OpenProtocolAttributes::GetProtocol) }.ok()?;
        let (w, h) = gop.current_mode_info().resolution();
        (w >= 320 && h >= 240).then(|| Screen { gop, splash: Splash::new(w as i32, h as i32) })
    }
    /// A picture is worth no error: whatever the firmware says, starting goes on.
    fn put(&mut self, x: i32, y: i32, w: i32, h: i32, px: &[u32]) {
        let px: Vec<BltPixel> = px.iter().map(|c| BltPixel::new((c >> 16) as u8, (c >> 8) as u8, *c as u8)).collect();
        let _ = self.gop.blt(BltOp::BufferToVideo { buffer: &px, src: BltRegion::Full, dest: (x as usize, y as usize), dims: (w as usize, h as usize) });
    }
}

/// Clear the screen and show the picture, with this much done (0 to 1).
pub fn show(done: f32) {
    system::with_stdout(|o| { let _ = o.clear(); let _ = o.enable_cursor(false); });
    let mut s = SCREEN.0.borrow_mut();
    if s.is_none() { *s = Screen::open() }
    let Some(screen) = s.as_mut() else { return println!("SigerOS") };
    let (w, h) = screen.gop.current_mode_info().resolution();
    let _ = screen.gop.blt(BltOp::VideoFill { color: BltPixel::new(0, 0, 0), dest: (0, 0), dims: (w, h) });
    let px = screen.splash.picture(done);
    screen.put(screen.splash.x, screen.splash.y, screen.splash.w, screen.splash.h, &px);
}

/// Light the siger up to here.
pub fn progress(done: f32) {
    if let Some(s) = SCREEN.0.borrow_mut().as_mut() { let (x, y, w, h, px) = s.splash.siger(done); s.put(x, y, w, h, &px) }
}

/// Take the picture away, to make room for text.
pub fn hide() { system::with_stdout(|o| { let _ = o.clear(); }); }

/// One line of text at the bottom of the picture, or none.
pub fn note(text: &str) {
    if SCREEN.0.borrow().is_none() { if !text.is_empty() { println!("{text}") } return }
    let (columns, rows) = system::with_stdout(|o| o.current_mode().ok().flatten().map_or((80, 25), |m| (m.columns(), m.rows())));
    // Not the last column: writing there would scroll the picture on some computers.
    let go = |x| system::with_stdout(|o| { let _ = o.set_cursor_position(x, rows.saturating_sub(3)); });
    go(0);
    print!("{:1$}", "", columns - 1);
    go(columns.saturating_sub(text.len()) / 2);
    print!("{text}");
    system::with_stdout(|o| { let _ = o.set_cursor_position(0, 0); });
}
