// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! Work done beside the desktop, which must never wait for a disk or for another computer.
use std::io::Write;
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::process::{Command, Stdio};
use std::sync::mpsc::{channel, Receiver};

pub struct Job<T> { done: Option<UnixStream>, result: Receiver<T> }

impl<T: Send + 'static> Job<T> {
    pub fn start(f: impl FnOnce() -> T + Send + 'static) -> Job<T> {
        let (tx, result) = channel();
        let (done, theirs) = UnixStream::pair().map_or((None, None), |(a, b)| (Some(a), Some(b)));
        std::thread::spawn(move || {
            let _ = tx.send(f());
            // Closing its end wakes the desktop up.
            drop(theirs);
        });
        Job { done, result }
    }
    /// Becomes readable when the work is done.
    pub fn fd(&self) -> Option<i32> { self.done.as_ref().map(|d| d.as_raw_fd()) }
    pub fn take(&self) -> Option<T> { self.result.try_recv().ok() }
}

/// What a command said. The code is -1 if it did not run or was killed.
pub struct Said { pub code: i32, pub out: String, pub err: String }

/// Runs `smb` with the password on its input, where other users cannot see it.
pub fn smb(args: &[&str], password: &str) -> Said {
    let program = std::env::var_os("AMR_SMB").unwrap_or_else(|| "/bin/smb".into());
    let run = || {
        let mut p = Command::new(program).args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
        if let Some(mut i) = p.stdin.take() { let _ = writeln!(i, "{password}"); }
        p.wait_with_output()
    };
    let text = |b: &[u8]| String::from_utf8_lossy(b).trim_end().to_string();
    match run() {
        Ok(o) => Said { code: o.status.code().unwrap_or(-1), out: text(&o.stdout), err: text(&o.stderr) },
        Err(e) => Said { code: -1, out: String::new(), err: e.to_string() },
    }
}
