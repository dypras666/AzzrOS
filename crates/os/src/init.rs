// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! PID 1: bring the machine up, keep the services running, take it down cleanly.
//! It must never end: the kernel would panic. Should it fail all the same, it starts over in place (see `guard`).
use crate::{disk, homes, modules, session, smb, smbd, tools, update};
use std::fs;
use std::os::unix::fs::symlink;
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering::Relaxed};
use std::time::{Duration, Instant};

struct Service { argv: &'static [&'static str], tty: Option<String>, pid: i32, started: Instant, wait: Duration }

fn say(s: &str) { eprintln!("init: {s}") }

/// A new version is on trial: any failure should end in a restart, which goes back to the previous one.
static TRIAL: AtomicBool = AtomicBool::new(false);
/// What to start over with, made in advance: nothing can be allocated any more when it is needed.
struct Next { path: *const libc::c_char, argv: [*const libc::c_char; 2], env: [*const libc::c_char; 2], count: *mut u8 }
static NEXT: AtomicPtr<Next> = AtomicPtr::new(std::ptr::null_mut());

/// If this process ended the kernel would panic, so instead of ending it is replaced by a fresh copy of itself.
fn again() -> ! {
    unsafe {
        let n = NEXT.load(Relaxed);
        if !TRIAL.load(Relaxed) && !n.is_null() { libc::execve((*n).path, (*n).argv.as_ptr(), (*n).env.as_ptr()); }
        libc::sync();
        libc::reboot(libc::LINUX_REBOOT_CMD_RESTART);
        loop { libc::pause(); }
    }
}
extern "C" fn fault(_: i32) { again() }

/// Catches errors in our own code and faults alike. `times`: how often this has happened in a row.
fn guard(times: u8) {
    let count = format!("AMR_AGAIN={}\0", (times + 1).min(9)).into_bytes().leak();
    let next = Next { path: c"/bin/amros".as_ptr(), argv: [c"init".as_ptr(), std::ptr::null()], env: [count.as_ptr().cast(), std::ptr::null()], count: &mut count[10] };
    NEXT.store(Box::leak(Box::new(next)), Relaxed);
    std::panic::set_hook(Box::new(|i| { say(&format!("internal error, starting over: {i}")); again() }));
    unsafe {
        let mut a: libc::sigaction = std::mem::zeroed();
        a.sa_sigaction = fault as extern "C" fn(i32) as usize;
        // The new copy would inherit a blocked signal.
        a.sa_flags = libc::SA_ONSTACK | libc::SA_NODEFER;
        for s in [libc::SIGSEGV, libc::SIGBUS, libc::SIGILL, libc::SIGFPE, libc::SIGABRT, libc::SIGTRAP, libc::SIGSYS] { libc::sigaction(s, &a, std::ptr::null_mut()); }
    }
}

pub fn run() -> ! {
    let born = Instant::now();
    let times: u8 = std::env::var("AMR_AGAIN").ok().and_then(|n| n.parse().ok()).unwrap_or(0);
    guard(times);
    if times > 0 {
        // The services of the previous copy are still there. Wait longer each time, in case it fails at once again.
        unsafe { libc::kill(-1, libc::SIGKILL); while libc::waitpid(-1, std::ptr::null_mut(), 0) > 0 {} }
        std::thread::sleep(Duration::from_secs(times as u64 - 1));
    }
    let mounts = fs::read_to_string("/proc/self/mounts").unwrap_or_default();
    let mounted = |d: &str| mounts.lines().any(|l| l.split(' ').nth(1) == Some(d));
    for (src, dst, kind, opt) in [("proc", "/proc", "proc", ""), ("sys", "/sys", "sysfs", ""), ("dev", "/dev", "devtmpfs", "mode=755"), ("pts", "/dev/pts", "devpts", "mode=620,ptmxmode=666"),
                                  ("tmp", "/tmp", "tmpfs", "mode=1777"), ("run", "/run", "tmpfs", "mode=755")] {
        if mounted(dst) { continue }
        let _ = fs::create_dir_all(dst);
        if let Err(e) = disk::mount(src, dst, kind, libc::MS_NOSUID, opt) { say(&format!("{dst}: {e}")) }
    }
    std::env::set_var("PATH", "/bin:/usr/bin");
    std::env::set_var("HOME", "/root");
    std::env::set_var("TERM", "linux");
    let _ = symlink("/proc/self/fd", "/dev/fd");
    for t in tools::NAMES { let _ = symlink("/bin/amros", format!("/bin/{t}")); }
    // Lose at most a few seconds of writes when someone pulls the plug.
    let _ = fs::write("/proc/sys/vm/dirty_writeback_centisecs", "200");
    let _ = fs::write("/proc/sys/vm/dirty_expire_centisecs", "500");
    let _ = fs::write("/proc/sys/kernel/printk", "3");
    let _ = fs::write("/proc/sys/net/ipv4/ping_group_range", "0 2147483647");
    // Should the kernel itself panic, restart rather than stand still.
    let _ = fs::write("/proc/sys/kernel/panic", "10");
    // Boards without a battery-backed clock start in 1970; the build date is a better guess until NTP answers.
    if let Some(t) = fs::read_to_string("/etc/build-time").ok().and_then(|s| s.trim().parse::<i64>().ok()) {
        unsafe { if (libc::time(std::ptr::null_mut()) as i64) < t { libc::clock_settime(libc::CLOCK_REALTIME, &libc::timespec { tv_sec: t as _, tv_nsec: 0 }); } }
    }

    // Take these through sigtimedwait below rather than through handlers.
    let mut set: libc::sigset_t = unsafe { std::mem::zeroed() };
    unsafe {
        libc::sigemptyset(&mut set);
        for s in [libc::SIGCHLD, libc::SIGTERM, libc::SIGINT, libc::SIGUSR2] { libc::sigaddset(&mut set, s); }
        libc::pthread_sigmask(libc::SIG_BLOCK, &set, std::ptr::null_mut());
        libc::reboot(libc::LINUX_REBOOT_CMD_CAD_OFF);
    }

    let events = modules::Uevents::open();
    let mods = modules::Modules::load();
    for m in ["nls_iso8859_1", "nls_ascii", "usbhid", "hid_generic"] { mods.insert(m); }
    mods.coldplug();
    if let Some(e) = events { let _ = std::thread::Builder::new().spawn(move || e.follow(&mods)); }

    let attach = || if mounted("/data") { Ok(()) } else { disk::attach() };
    match attach().and_then(|_| fs::create_dir_all(homes::KEPT)) {
        Ok(()) => say("files are kept on the data partition"),
        Err(e) => { say(&format!("running from memory: {e}")); std::env::set_var("AMR_VOLATILE", "1") }
    }
    let store = accounts::Store::system();
    if let Err(e) = store.restore() { say(&format!("accounts: {e}")) }
    session::set_host_name(&store.host());
    // Only the first user can have files from before there were accounts, if the wizard was cut short.
    if let Some(u) = store.users().first() { if let Err(e) = homes::adopt(&u.name) { say(&format!("old files: {e}")) } }
    // After the accounts, whose files no package can then replace, and before the desktop looks for programs.
    if std::env::var_os("AMR_VOLATILE").is_none() && !mounted(homes::PROGRAMS) { if let Err(e) = homes::show_programs(&crate::dpkg::system().store()) { say(&format!("programs: {e}")) } }
    for (f, e) in crate::dpkg::system().restore() { say(&format!("{f}: {e}")) }
    for (f, e) in crate::store::Store::system().restore() { say(&format!("store: {f}: {e}")) }
    for e in crate::images::sync() { say(&e) }
    update::at_boot();
    TRIAL.store(update::on_trial(), Relaxed);
    let screen = update::needs_screen();

    let cmdline = fs::read_to_string("/proc/cmdline").unwrap_or_default();
    // How long a new version may take to bring everything up.
    let patience = Duration::from_secs(cmdline.split_whitespace().find_map(|w| w.strip_prefix("amr.trial=")?.parse().ok()).unwrap_or(90));
    let mut services = vec![];
    let mut add = |argv: &'static [&'static str], tty| services.push(Service { argv, tty, pid: 0, started: Instant::now(), wait: Duration::ZERO });
    if !cmdline.split_whitespace().any(|w| w == "amr.nodesktop") { add(&["desktop"], None) }
    add(&["netd"], None);
    add(&["smbd"], None);
    add(&["vncd"], None);
    // A shell on a serial port, for boards without a screen, when the boot options ask for one.
    if let Some(t) = cmdline.split_whitespace().filter_map(|w| w.strip_prefix("console=")).map(|t| t.split(',').next().unwrap_or(t)).rfind(|t| t.starts_with("ttyS") || t.starts_with("ttyAMA")) {
        add(&["login"], Some(format!("/dev/{t}")));
    }
    say("ready");

    loop {
        if TRIAL.load(Relaxed) {
            // Passed once the desktop has stayed up for a while; without a screen, a shell or the network will do.
            let up = |s: &Service| s.pid != 0 && s.started.elapsed() > Duration::from_secs(12);
            let desktop = services.iter().find(|s| s.argv[0] == "desktop").filter(|_| screen);
            if desktop.map_or_else(|| services.iter().any(|s| s.argv[0] != "desktop" && up(s)), up) {
                TRIAL.store(false, Relaxed);
                let _ = fs::write("/proc/sys/kernel/panic_on_oops", "0");
                update::confirm();
            } else if born.elapsed() > patience {
                say("the new version does not work; restarting with the previous one");
                down(libc::LINUX_REBOOT_CMD_RESTART);
            }
        }
        // What went wrong long ago no longer counts.
        if times > 0 && born.elapsed() > Duration::from_secs(60) { unsafe { NEXT.load(Relaxed).as_ref().inspect(|n| n.count.write_volatile(b'1')); } }
        for s in &mut services { if s.pid == 0 && s.started.elapsed() >= s.wait { start(s) } }
        let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
        let sig = unsafe { libc::sigtimedwait(&set, &mut info, &libc::timespec { tv_sec: 1, tv_nsec: 0 }) };
        if TRIAL.load(Relaxed) && matches!(sig, libc::SIGUSR2 | libc::SIGTERM | libc::SIGINT) { update::undecided() }
        match sig { libc::SIGUSR2 => down(libc::LINUX_REBOOT_CMD_POWER_OFF), libc::SIGTERM | libc::SIGINT => down(libc::LINUX_REBOOT_CMD_RESTART), _ => {} }
        loop {
            let pid = unsafe { libc::waitpid(-1, std::ptr::null_mut(), libc::WNOHANG) };
            if pid <= 0 { break }
            if let Some(s) = services.iter_mut().find(|s| s.pid == pid) {
                // Something that keeps dying is restarted less and less often.
                s.wait = if s.started.elapsed() > Duration::from_secs(10) { Duration::ZERO } else { (s.wait * 2).clamp(Duration::from_secs(1), Duration::from_secs(30)) };
                say(&format!("{} stopped, restarting in {}s", s.argv[0], s.wait.as_secs()));
                s.pid = 0;
                s.started = Instant::now();
            }
        }
    }
}

fn start(s: &mut Service) {
    let mut c = Command::new("/bin/amros");
    c.args(s.argv).current_dir("/");
    if let Some(t) = &s.tty {
        let Ok(f) = fs::OpenOptions::new().read(true).write(true).open(t) else { s.started = Instant::now(); s.wait = Duration::from_secs(30); return };
        let (Ok(a), Ok(b)) = (f.try_clone(), f.try_clone()) else { return };
        c.stdin(a).stdout(b).stderr(f);
    } else { c.stdin(Stdio::null()); }
    unsafe { c.pre_exec(|| {
        // The signals init waits for are blocked in it. Left that way, nothing it starts could be stopped by `kill`.
        let mut none: libc::sigset_t = std::mem::zeroed();
        libc::sigemptyset(&mut none);
        libc::pthread_sigmask(libc::SIG_SETMASK, &none, std::ptr::null_mut());
        libc::setsid(); libc::ioctl(0, libc::TIOCSCTTY as _, 0); Ok(())
    }) };
    s.started = Instant::now();
    match c.spawn() { Ok(p) => s.pid = p.id() as i32, Err(e) => { say(&format!("{}: {e}", s.argv[0])); s.wait = Duration::from_secs(5) } }
}

fn down(how: i32) -> ! {
    say("shutting down");
    unsafe {
        libc::kill(-1, libc::SIGTERM);
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(3) { if libc::waitpid(-1, std::ptr::null_mut(), libc::WNOHANG) < 0 { break } libc::usleep(20_000); }
        libc::kill(-1, libc::SIGKILL);
        libc::usleep(50_000);
        // The kernel's file server holds on to the shared folder, and a network folder may never answer again.
        smbd::stop();
        for p in smb::mounted() { if let Ok(p) = std::ffi::CString::new(p) { libc::umount2(p.as_ptr(), libc::MNT_FORCE | libc::MNT_DETACH); } }
        libc::sync();
        crate::images::detach();
        for d in fs::read_dir("/home").into_iter().flatten().flatten() { if let Ok(p) = std::ffi::CString::new(d.path().into_os_string().into_encoded_bytes()) { libc::umount2(p.as_ptr(), 0); } }
        // This shows a part of the partition too, and would keep it in use.
        if let Ok(p) = std::ffi::CString::new(homes::PROGRAMS) { libc::umount2(p.as_ptr(), 0); }
        let p = c"/data";
        if libc::umount2(p.as_ptr(), 0) != 0 { libc::mount(std::ptr::null(), p.as_ptr(), std::ptr::null(), libc::MS_REMOUNT | libc::MS_RDONLY, std::ptr::null()); }
        libc::sync();
        libc::reboot(how);
        loop { libc::pause(); }
    }
}
