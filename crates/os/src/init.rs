//! PID 1: bring the machine up, keep the services running, take it down cleanly.
//! It must never panic or return: the kernel would stop with it.
use crate::{disk, homes, kernel, modules, session, smb, smbd, tools};
use std::fs;
use std::os::unix::fs::symlink;
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

struct Service { argv: &'static [&'static str], tty: Option<String>, pid: i32, started: Instant, wait: Duration }

fn say(s: &str) { eprintln!("init: {s}") }

pub fn run() -> ! {
    for (src, dst, kind, opt) in [("proc", "/proc", "proc", ""), ("sys", "/sys", "sysfs", ""), ("dev", "/dev", "devtmpfs", "mode=755"), ("pts", "/dev/pts", "devpts", "mode=620,ptmxmode=666"),
                                  ("tmp", "/tmp", "tmpfs", "mode=1777"), ("run", "/run", "tmpfs", "mode=755")] {
        let _ = fs::create_dir_all(dst);
        if let Err(e) = disk::mount(src, dst, kind, libc::MS_NOSUID, opt) { say(&format!("{dst}: {e}")) }
    }
    std::env::set_var("PATH", "/bin");
    std::env::set_var("HOME", "/root");
    std::env::set_var("TERM", "linux");
    let _ = symlink("/proc/self/fd", "/dev/fd");
    for t in tools::NAMES { let _ = symlink("/bin/amros", format!("/bin/{t}")); }
    // Lose at most a few seconds of writes when someone pulls the plug.
    let _ = fs::write("/proc/sys/vm/dirty_writeback_centisecs", "200");
    let _ = fs::write("/proc/sys/vm/dirty_expire_centisecs", "500");
    let _ = fs::write("/proc/sys/kernel/printk", "3");
    let _ = fs::write("/proc/sys/net/ipv4/ping_group_range", "0 2147483647");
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

    match disk::attach().and_then(|_| fs::create_dir_all(homes::KEPT)) {
        Ok(()) => say("files are kept on the data partition"),
        Err(e) => { say(&format!("running from memory: {e}")); std::env::set_var("AMR_VOLATILE", "1") }
    }
    let store = accounts::Store::system();
    if let Err(e) = store.restore() { say(&format!("accounts: {e}")) }
    session::set_host_name(&store.host());
    // Only the first user can have files from before there were accounts, if the wizard was cut short.
    if let Some(u) = store.users().first() { if let Err(e) = homes::adopt(&u.name) { say(&format!("old files: {e}")) } }

    let cmdline = fs::read_to_string("/proc/cmdline").unwrap_or_default();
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

    // A kernel on trial has passed once the desktop has stayed up for a while.
    let mut trial = true;
    loop {
        if trial && services.iter().any(|s| (s.argv[0] == "desktop" || s.tty.is_some()) && s.pid != 0 && s.started.elapsed() > Duration::from_secs(12)) {
            trial = false;
            if kernel::confirm() { say("the new kernel works and will be kept") }
        }
        for s in &mut services { if s.pid == 0 && s.started.elapsed() >= s.wait { start(s) } }
        let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
        let sig = unsafe { libc::sigtimedwait(&set, &mut info, &libc::timespec { tv_sec: 1, tv_nsec: 0 }) };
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
        for d in fs::read_dir("/home").into_iter().flatten().flatten() { if let Ok(p) = std::ffi::CString::new(d.path().into_os_string().into_encoded_bytes()) { libc::umount2(p.as_ptr(), 0); } }
        let p = c"/data";
        if libc::umount2(p.as_ptr(), 0) != 0 { libc::mount(std::ptr::null(), p.as_ptr(), std::ptr::null(), libc::MS_REMOUNT | libc::MS_RDONLY, std::ptr::null()); }
        libc::sync();
        libc::reboot(how);
        loop { libc::pause(); }
    }
}
