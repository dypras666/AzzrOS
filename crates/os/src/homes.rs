// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! Everyone's files. They lie on the data partition, which is FAT and knows no owners. So the partition is closed to
//! all but root, and each home is mounted from it with the owner's number put in place of root's.
use accounts::User;
use std::ffi::CString;
use std::fs::{self, File};
use std::io::{self, Read};
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::Path;

pub const KEPT: &str = "/data/home";
/// Where the large files of installed programs can be read, and the group that may: everybody with an account.
pub const PROGRAMS: &str = "/run/packages";
pub const USERS: u32 = 100;
const OLD: &str = "/data/home.old";
const FOLDERS: [&str; 2] = ["Dokumen", "Unduhan"];

fn check(r: libc::c_long) -> io::Result<i32> { if r < 0 { Err(io::Error::last_os_error()) } else { Ok(r as i32) } }
fn path(p: &Path) -> io::Result<CString> { CString::new(p.as_os_str().as_bytes()).map_err(io::Error::other) }

/// Make sure the user's home is there and is theirs.
pub fn attach(u: &User) -> io::Result<()> {
    fs::create_dir_all(&u.home)?;
    if !Path::new(KEPT).is_dir() {
        for d in std::iter::once(u.home.clone()).chain(FOLDERS.map(|f| u.home.join(f))) {
            fs::create_dir_all(&d)?;
            std::os::unix::fs::chown(&d, Some(u.uid), Some(u.gid))?;
            fs::set_permissions(&d, fs::Permissions::from_mode(0o700))?;
        }
        return Ok(());
    }
    let kept = Path::new(KEPT).join(&u.name);
    for f in FOLDERS { fs::create_dir_all(kept.join(f))? }
    if is_mounted(&u.home) { return Ok(()) }
    // The second line lets root make files there as well.
    let ids = |id: u32| format!("0 {id} 1\n1 0 1\n");
    mount_as(&kept, &u.home, &ids(u.uid), &ids(u.gid), false)
}

/// Show the kept packages to all users, to read only. The partition itself stays closed to them.
pub fn show_programs(kept: &Path) -> io::Result<()> {
    fs::create_dir_all(kept)?;
    fs::create_dir_all(PROGRAMS)?;
    mount_as(kept, Path::new(PROGRAMS), "0 0 1\n", &format!("0 {USERS} 1\n"), true)
}

fn is_mounted(p: &Path) -> bool { matches!((fs::metadata(p), fs::metadata("/home")), (Ok(a), Ok(b)) if a.dev() != b.dev()) }

/// Take a home away again; `wipe` deletes the files too.
pub fn detach(u: &User, wipe: bool) -> io::Result<()> {
    if is_mounted(&u.home) { check(unsafe { libc::umount2(path(&u.home)?.as_ptr(), 0) } as _)?; }
    if wipe {
        let kept = Path::new(KEPT).join(&u.name);
        if kept.is_dir() { fs::remove_dir_all(kept)? }
        return fs::remove_dir_all(&u.home);
    }
    // Without a data partition the files are in the directory itself and stay there.
    let _ = fs::remove_dir(&u.home);
    Ok(())
}

/// Whether there are files from before there were accounts. They lay in KEPT itself, always with this folder.
pub fn is_old() -> bool { Path::new(OLD).is_dir() || fs::read_dir(KEPT).into_iter().flatten().flatten().any(|e| e.file_name() == FOLDERS[0]) }

/// Give those files to the first user. Can be cut short at any point and done again.
pub fn adopt(name: &str) -> io::Result<()> {
    if !is_old() { return Ok(()) }
    if !Path::new(OLD).is_dir() { fs::rename(KEPT, OLD)? }
    fs::create_dir_all(KEPT)?;
    fs::rename(OLD, Path::new(KEPT).join(name))?;
    unsafe { libc::sync() };
    Ok(())
}

#[repr(C)] struct MountAttr { set: u64, clear: u64, propagation: u64, userns: u64 }

fn mount_as(from: &Path, to: &Path, uids: &str, gids: &str, read_only: bool) -> io::Result<()> {
    const CLONE: u32 = 1;
    const EMPTY_PATH: u32 = 0x1000;
    let (nosuid, nodev, idmap) = (2u64, 4u64, 0x10_0000u64);
    let map = mapping(uids, gids)?;
    let (from, to, none) = (path(from)?, path(to)?, c"");
    unsafe {
        let tree = File::from_raw_fd(check(libc::syscall(libc::SYS_open_tree, libc::AT_FDCWD, from.as_ptr(), CLONE | libc::O_CLOEXEC as u32))?);
        let a = MountAttr { set: read_only as u64 | nosuid | nodev | idmap, clear: 0, propagation: 0, userns: map.as_raw_fd() as u64 };
        check(libc::syscall(libc::SYS_mount_setattr, tree.as_raw_fd(), none.as_ptr(), EMPTY_PATH, &a, size_of::<MountAttr>()))?;
        check(libc::syscall(libc::SYS_move_mount, tree.as_raw_fd(), none.as_ptr(), libc::AT_FDCWD, to.as_ptr(), 4u32 /* the first path is empty */))?;
    }
    Ok(())
}

/// A user namespace in which root's files belong to somebody else. The kernel takes such a table only from a process that lives in one.
fn mapping(uids: &str, gids: &str) -> io::Result<File> {
    let mut p = [0; 2];
    check(unsafe { libc::pipe2(p.as_mut_ptr(), libc::O_CLOEXEC) } as _)?;
    let (mut r, w) = unsafe { (File::from_raw_fd(p[0]), File::from_raw_fd(p[1])) };
    let pid = check(unsafe { libc::fork() } as _)?;
    if pid == 0 {
        // Only system calls from here on: another thread may hold any lock.
        unsafe {
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL);
            if libc::unshare(libc::CLONE_NEWUSER) == 0 { libc::write(p[1], [1u8].as_ptr().cast(), 1); loop { libc::pause(); } }
            libc::_exit(1);
        }
    }
    drop(w);
    let ns = (|| {
        r.read_exact(&mut [0])?;
        for (f, ids) in [("uid_map", uids), ("gid_map", gids)] { fs::write(format!("/proc/{pid}/{f}"), ids)? }
        File::open(format!("/proc/{pid}/ns/user"))
    })();
    unsafe { libc::kill(pid, libc::SIGKILL); libc::waitpid(pid, std::ptr::null_mut(), 0); }
    ns
}
