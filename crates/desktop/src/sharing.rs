//! What this computer shows to others on the network. The desktop changes it; the servers read it and report back.
use crate::app::{home, write_atomic};
use std::path::PathBuf;

/// The name others sign in with to reach the shared folder.
pub const USER: &str = "azzros";
/// The shared folder, as others see it and inside the home folder.
pub const FOLDER: &str = "Publik";
pub const FILES_STATUS: &str = "/run/sharing-files";
pub const SCREEN_STATUS: &str = "/run/sharing-screen";
/// Where the desktop leaves its picture for the screen server.
pub const PICTURE: &str = "/run/screen";

/// The passwords are separate, because the one for the screen gives away far more than the one for the folder.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Sharing { pub files: bool, pub screen: bool, pub files_password: String, pub screen_password: String }

/// Eight characters, which is all that VNC can use, without any that look alike.
pub fn new_password() -> String {
    use std::io::Read;
    const LETTERS: &[u8; 32] = b"abcdefghjkmnpqrstuvwxyz2345678+=";
    let mut b = [0u8; 8];
    if std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut b)).is_err() { return String::new() }
    b.iter().map(|x| LETTERS[(x & 31) as usize] as char).collect()
}

impl Sharing {
    fn path() -> PathBuf { home().join(".config/sharing.conf") }
    pub fn load() -> Self { Self::parse(&std::fs::read_to_string(Self::path()).unwrap_or_default()) }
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
