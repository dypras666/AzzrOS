// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! What a user shows to others on the network, for as long as they are logged in.
//! The desktop changes it; the servers, which run as root, read it and report back.
use crate::app::{home, write_atomic};
use std::io::Read;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

const CONFIG: &str = ".config/sharing.conf";

/// The shared folder, as others see it and inside the home folder.
pub const FOLDER: &str = "Publik";
pub const FILES_STATUS: &str = "/run/sharing-files";
pub const SCREEN_STATUS: &str = "/run/sharing-screen";
/// Where the desktop leaves its picture for the screen server. It is there while the screen is shared.
pub const PICTURE: &str = "/run/screen";

/// The passwords are separate, because the one for the screen gives away far more than the one for the folder.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Sharing { pub files: bool, pub screen: bool, pub files_password: String, pub screen_password: String }

/// Eight characters, which is all that VNC can use, without any that look alike.
pub fn new_password() -> String {
    const LETTERS: &[u8; 32] = b"abcdefghijkmnpqrstuvwxyz23456789";
    let mut b = [0u8; 8];
    if std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut b)).is_err() { return String::new() }
    b.iter().map(|x| LETTERS[(x & 31) as usize] as char).collect()
}

impl Sharing {
    fn path() -> PathBuf { home().join(CONFIG) }
    pub fn load() -> Self { Self::parse(&std::fs::read_to_string(Self::path()).unwrap_or_default()) }
    /// The choice of whoever lives in `home`. For root, who must not be led to other files or kept waiting by them.
    pub fn of(home: &Path) -> Self {
        let read = || {
            let f = std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(home.join(CONFIG)).ok()?;
            let mut s = String::new();
            f.metadata().ok()?.is_file().then_some(())?;
            f.take(4096).read_to_string(&mut s).ok()?;
            Some(Self::parse(&s))
        };
        read().unwrap_or_default()
    }
    pub fn parse(text: &str) -> Self {
        let mut s = Self::default();
        for (k, v) in text.lines().filter_map(|l| l.split_once('=')) {
            match k { "files" => s.files = v == "1", "screen" => s.screen = v == "1", "files_password" => s.files_password = v.into(), "screen_password" => s.screen_password = v.into(), _ => {} }
        }
        // Nothing is ever shared without a password.
        s.files &= !s.files_password.is_empty();
        s.screen &= !s.screen_password.is_empty();
        s
    }
    pub fn serialize(&self) -> String {
        format!("files={}\nscreen={}\nfiles_password={}\nscreen_password={}\n", self.files as u8, self.screen as u8, self.files_password, self.screen_password)
    }
    pub fn save(&self) -> std::io::Result<()> { write_atomic(&Self::path(), self.serialize().as_bytes()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nothing_is_shared_without_a_password() {
        let mut s = Sharing { files: true, screen: true, files_password: new_password(), screen_password: String::new() };
        assert_eq!(s.files_password.len(), 8);
        let back = Sharing::parse(&s.serialize());
        s.screen = false;
        assert_eq!(back, s);
        assert_eq!(Sharing::parse(""), Sharing::default());
        assert_eq!(Sharing::parse("files=1\n"), Sharing::default());
    }
}
