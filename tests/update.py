#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
# SPDX-License-Identifier: MIT

"""Updates in a virtual machine, with everything that can go wrong on the way: a connection that breaks, a power cut,
a version that makes the kernel panic, one whose desktop never comes up, a crash of PID 1.
  tests/update.py KERNELDIR [scenario...]     KERNELDIR: build/kernel-...
Needs openssl and QEMU. Builds its own image and packages, with a signing key that is thrown away afterwards."""
import concurrent.futures, glob, http.server, json, os, re, shutil, socket, subprocess, sys, tempfile, threading, time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
TMP = tempfile.mkdtemp(prefix="sigeros-update-")
FW = next(p for p in ("/opt/homebrew/share/qemu/edk2-aarch64-code.fd", "/usr/local/share/qemu/edk2-aarch64-code.fd", "/usr/share/AAVMF/AAVMF_CODE.fd") if os.path.exists(p))
MAC = sys.platform == "darwin"
TARGET = "aarch64-unknown-linux-musl"
PASSWORD = "rahasia"


def run(*a, **env):
    r = subprocess.run(a, cwd=ROOT, env={**os.environ, **env}, capture_output=True, text=True)
    if r.returncode:
        raise SystemExit(f"{a}: {r.stdout}{r.stderr}")
    return r.stdout


def build():
    """Two versions of the system that differ only in their number. Speed of building matters more than size here."""
    fast = dict(CARGO_PROFILE_RELEASE_LTO="off", CARGO_PROFILE_RELEASE_CODEGEN_UNITS="16", CARGO_TARGET_AARCH64_UNKNOWN_LINUX_MUSL_LINKER="rust-lld")

    def system(v):
        # A directory each, so that neither has to be built again when nothing has changed.
        run("cargo", "build", "--release", "-p", "os", "--target", TARGET, SIGEROS_VERSION=v, CARGO_TARGET_DIR=f"target/test-{v}", **fast)
        shutil.copy(f"{ROOT}/target/test-{v}/{TARGET}/release/amros", f"{TMP}/amros-{v}")

    jobs = [lambda: system("0.1.0"), lambda: system("0.1.1"),
        lambda: run("rustc", "-O", "-C", "strip=symbols", "-C", "panic=abort", "--target", TARGET, "-C", "linker=rust-lld", "-o", f"{TMP}/amros-broken", "tests/broken/init.rs", SIGEROS_VERSION="0.1.2"),
        lambda: run("cargo", "build", "--release", "--target", "aarch64-unknown-uefi", "--manifest-path", "crates/loader/Cargo.toml", CARGO_TARGET_DIR="target/loader"),
        lambda: run("cargo", "build", "--release", "-p", "mkimage", "-p", "mkrepo", CARGO_TARGET_DIR="target/tools", CARGO_PROFILE_RELEASE_STRIP="false", CARGO_PROFILE_RELEASE_LTO="off")]
    with concurrent.futures.ThreadPoolExecutor(3) as ex:
        for j in [ex.submit(j) for j in jobs]:
            j.result()
    run("openssl", "genrsa", "-out", f"{TMP}/key.pem", "2048")
    run("target/tools/release/mkrepo", "key", "--private", f"{TMP}/key.pem", "--out", f"{TMP}/key.asc")
    with open(f"{TMP}/source", "w") as f:
        f.write("http://10.0.2.2:1/nowhere")
    run("target/tools/release/mkimage", "--kernel", sys.argv[1], "--profile", "vm", "--cmdline", "loglevel=4 console=tty0 console=ttyAMA0 panic=10 amr.trial=30", "--amros", f"{TMP}/amros-0.1.0",
        "--loader", "target/loader/aarch64-unknown-uefi/release/loader.efi", "--out", f"{TMP}/new.img", "--update-source", f"{TMP}/source", "--update-key", f"{TMP}/key.asc")
    os.truncate(f"{TMP}/new.img", 1 << 30)


def prepare():
    """What all scenarios start from: a computer with an administrator, who is logged in on the screen, and an ordinary user."""
    vm = VM("base", "new")
    try:
        at = 0
        for q, a in ((r"Computer name \[.*?\]: ", "sigeros"), (r"UTC \[7\]: ", ""), (r"full name: ", "Budi Santoso"), (r"User name \[\w+\]: ", ""), (r"New password: ", PASSWORD), (r"Repeat it: ", PASSWORD)):
            at = vm.answer(q, a, at, 60)
        vm.up(0)
        vm.sh("echo kopi-susu | useradd -P -c 'Sari Dewi' sari; usermod --autologin yes budi")
        vm.ser.sendall(b"poweroff\r")
        vm.p.wait(20)
    finally:
        vm.p.kill()


def publish(repo, version, binary, kind="patch"):
    with open(f"{TMP}/notes-{repo}", "w") as f:
        f.write("Fixes one thing.\nAnd another.\n")
    run("target/tools/release/mkrepo", "add", "--repo", f"{TMP}/repo/{repo}", "--private", f"{TMP}/key.pem", "--amros", f"{TMP}/amros-{binary}", "--version", version, "--kind", kind, "--notes", f"{TMP}/notes-{repo}")


def renew(repo, *at):
    run("target/tools/release/mkrepo", "renew", "--repo", f"{TMP}/repo/{repo}", "--private", f"{TMP}/key.pem", *at)


class Server(http.server.BaseHTTPRequestHandler):
    """Serves the repositories. `faults[repo]` holds what to do with the next downloads of a package: ("cut", bytes) or ("stall", bytes)."""
    faults, ranges, asked = {}, {}, {}

    def do_GET(self):
        repo = self.path.split("/")[1]
        if self.path.endswith("/InRelease"):
            self.asked[repo] = self.asked.get(repo, 0) + 1
        try:
            with open(f"{TMP}/repo{self.path}", "rb") as f:
                data = f.read()
        except OSError:
            return self.send_error(404)
        m = re.match(r"bytes=(\d+)-", self.headers.get("Range", ""))
        at = int(m[1]) if m else 0
        self.send_response(206 if m else 200)
        if m:
            self.send_header("Content-Range", f"bytes {at}-{len(data) - 1}/{len(data)}")
        self.send_header("Content-Length", str(len(data) - at))
        self.end_headers()
        body, what = data[at:], None
        if self.path.endswith(".deb"):
            self.ranges.setdefault(repo, []).append(at)
            if self.faults.get(repo):
                what, n = self.faults[repo].pop(0)
                body = body[:n]
        try:
            self.wfile.write(body)
            self.wfile.flush()
            if what == "stall":
                time.sleep(20)
        except OSError:
            pass

    def log_message(self, *a):
        pass


def connect(path):
    end = time.time() + 10
    while True:
        s = socket.socket(socket.AF_UNIX)
        try:
            s.connect(path)
            return s
        except OSError:
            s.close()
            if time.time() > end:
                raise
            time.sleep(0.05)


class Failed(Exception):
    pass


class VM:
    def __init__(self, name, source="base"):
        self.name, self.disk, self.log, self.results = name, f"{TMP}/{name}.img", "", []
        subprocess.run(["cp", *(["-c"] if MAC else ["--reflink=auto", "--sparse=always"]), f"{TMP}/{source}.img", self.disk], check=True)
        self.on()

    def on(self):
        for n in ("ser", "qmp"):
            if os.path.exists(f"{TMP}/{self.name}.{n}"):
                os.unlink(f"{TMP}/{self.name}.{n}")
        self.p = subprocess.Popen(["qemu-system-aarch64", "-name", f"sigeros-test-{self.name}", "-M", "virt", "-accel", "hvf" if MAC else "tcg", "-cpu", "host" if MAC else "max", "-smp", "2", "-m", "512", "-bios", FW,
            "-drive", f"file={self.disk},format=raw,if=virtio", "-nic", "user,model=virtio-net-pci", "-device", "virtio-gpu-pci,xres=1280,yres=800", "-device", "qemu-xhci", "-device", "usb-kbd", "-device", "usb-tablet",
            "-display", "none", "-serial", f"unix:{TMP}/{self.name}.ser,server=on,wait=off", "-qmp", f"unix:{TMP}/{self.name}.qmp,server=on,wait=off"])
        self.ser = connect(f"{TMP}/{self.name}.ser")
        self.ser.settimeout(0.2)
        q = connect(f"{TMP}/{self.name}.qmp")
        self.q = q.makefile("rw")
        self.q.readline()
        self.qmp("qmp_capabilities")

    def qmp(self, cmd, **a):
        self.q.write(json.dumps({"execute": cmd, "arguments": a}) + "\n")
        self.q.flush()
        while "return" not in (r := json.loads(self.q.readline())):
            if "error" in r:
                raise Failed(str(r))
        return r["return"]

    def wait(self, pat, secs=30, start=0):
        end = time.time() + secs
        while not (m := re.search(pat, self.log[start:])):
            if time.time() > end or self.p.poll() is not None:
                raise Failed(f"never saw {pat!r}\n{self.log[start:][-3000:]}")
            try:
                self.log += self.ser.recv(65536).decode("utf8", "replace")
            except TimeoutError:
                pass
        return m

    def up(self, start):
        """Wait for a start to finish; returns what the serial line said on the way."""
        self.wait(r"init: ready", 60, start)
        self.wait(r"net: \w+ has 10\.0\.2\.15", 20, start)
        self.login(start)
        return self.log[start:]

    def answer(self, question, text, start, secs=20):
        """Answers a question on the serial line; returns where the log goes on after it."""
        end = start + self.wait(question, secs, start).end()
        time.sleep(0.1)  # what is typed before the terminal has switched modes is lost
        self.ser.sendall(f"{text}\r".encode())
        return end

    def login(self, start):
        """Logs in as the administrator and becomes root."""
        at = self.answer(r"login: ", "budi", start)  # a message may have come just before it
        at = self.answer(r"Password: ", PASSWORD, at)
        at += self.wait(r"\$\x1b\[0m ", 20, at).end()
        self.ser.sendall(b"sudo -s\r")
        at = self.answer(r"Password of budi: ", PASSWORD, at)
        self.wait(r"#\x1b\[0m ", 20, at)

    def sh(self, cmd, secs=30):
        at = len(self.log)
        self.ser.sendall(f"{cmd}; echo EN''D$?\r".encode())
        m = self.wait(r"(?s)END(\d+)\r?\n", secs, at)
        body = re.sub(r"\x1b\[[0-9;?]*[a-zA-Z]", "", self.log[at:at + m.start()])
        return int(m[1]), body.split("\n", 1)[1].replace("\r", "") if "\n" in body else ""

    def reboot(self):
        at = len(self.log)
        self.ser.sendall(b"reboot\r")
        return at

    def click(self, x, y):
        self.qmp("input-send-event", events=[{"type": "abs", "data": {"axis": a, "value": v * 32767 // (n - 1)}} for a, v, n in (("x", x, 1280), ("y", y, 800))])
        for down in (True, False):
            time.sleep(0.1)
            self.qmp("input-send-event", events=[{"type": "btn", "data": {"button": "left", "down": down}}])

    def shot(self, name):
        self.qmp("screendump", filename=f"{LOGS}/{self.name}-{name}.png", format="png")

    def check(self, ok, what, detail=""):
        self.results.append((bool(ok), f"{self.name}: {what}", "" if ok else str(detail)[-1500:]))

    def start(self):
        at = len(self.log)
        self.up(at)
        self.sh(f"update source http://10.0.2.2:{PORT}/{self.name}")

    def version(self):
        o = self.sh("update status")[1]  # what init says can come in between
        m = re.search(r"^\w+ \d+\.\d+\.\d+, kernel .*$", o, re.M)
        return m[0] if m else o


def normal(vm):
    """The list has expired, then the connection breaks twice; then the update works, survives a crash of PID 1, and is taken back by hand."""
    vm.start()
    renew(vm.name, "--at", str(int(time.time()) - 61 * 86400))
    c, o = vm.sh("update install system; update check system -m")
    vm.check(o.count("only valid until") == 2 and "0.1.1" not in o and vm.name not in Server.ranges, "a list that is too old is refused", o)
    renew(vm.name)
    c, o = vm.sh("update check -m")
    vm.check("system 0.1.1" in o and "note Fixes one thing." in o, "the new version is found", o)
    Server.faults[vm.name] = [("cut", 300000), ("cut", 100000)]
    c, o = vm.sh("su sari -c 'id -un; update; update install system; update rollback; update source http://example.com; update cancel; kernel update'")
    vm.check("sari\n" in o and "built in:" in o and o.count("only administrators") == 5, "an ordinary user can look, but not change anything", o)
    c, o = vm.sh("su budi -c 'id -un; update install system'", 90)
    vm.check(c == 0 and "budi\n" in o and "Continue" in o and Server.ranges[vm.name] == [0, 4 << 16, 5 << 16], "a broken connection is continued, not restarted", (Server.ranges, o))
    vm.check("after restart:  system 0.1.1" in vm.sh("update")[1], "it waits for a restart", o)
    at = vm.reboot()
    vm.up(at)
    # Restarting before it could prove itself is not a failure.
    at = vm.reboot()
    s = vm.up(at)
    # Logging in and becoming root, as was just done, needs a program that is setuid root.
    vm.check("Starting the new version" in s and "0.1.1" in vm.version() and "on trial" in vm.version(), "the new version runs on trial", s[-800:])
    vm.wait("the new version works and will be kept", 30, at)
    vm.check(" 0.1.1," in vm.version() and "on trial" not in vm.version(), "it is confirmed", vm.version())
    # The kernel would panic if PID 1 ended.
    at = len(vm.log)
    vm.ser.sendall(b"kill -11 1\r")
    vm.wait("init: ready", 30, at)
    vm.login(at)
    vm.check("panic" not in vm.log[at:].lower() and "amros desktop" in vm.sh("ps")[1] and "/home/budi" in vm.sh("df")[1], "PID 1 starts over after a crash, without a kernel panic", vm.log[at:])
    o = vm.sh("update history; log changes")[1]
    vm.check("installed: system 0.1.1; by budi" in o and "UTC  budi  update installed: system 0.1.1" in o, "it is written down who installed it", o)
    c, o = vm.sh("update rollback")
    at = vm.reboot()
    t = time.time(); vm.wait("reboot: Restarting", 10, at); t = time.time() - t
    vm.check(t < 2, "programs stop when asked to, so a restart does not wait for them", f"{t:.1f}s")
    vm.up(at)
    vm.check(c == 0 and " 0.1.0," in vm.version(), "going back by hand", vm.version())
    # Nobody has asked for anything since this start.
    asked, end = Server.asked[vm.name], time.time() + 40
    while Server.asked[vm.name] == asked and time.time() < end:
        time.sleep(0.5)
    time.sleep(2)
    vm.shot("notice")
    vm.check(Server.asked[vm.name] == asked + 1, "the desktop looks for a new version by itself", (asked, Server.asked[vm.name]))


def powercut(vm):
    """The plug is pulled in the middle of the download, and again right after installing."""
    vm.start()
    Server.faults[vm.name] = [("stall", 350000)]
    vm.ser.sendall(b"update install system\r")
    vm.wait(r"download 1\d%", 40)  # it stalls at 15% of a package of 2.3 MB
    time.sleep(1)
    vm.p.kill(); vm.p.wait()
    at = len(vm.log)
    vm.on()
    vm.up(at)
    o = vm.sh("update")[1]
    vm.check("unfinished:     system 0.1.1 (320.0 KB of" in o, "the unfinished update is remembered", o)
    c, o = vm.sh("update resume", 60)
    vm.check(c == 0 and "Resume:1" in o and Server.ranges[vm.name] == [0, 5 << 16], "it is resumed where it stopped", (Server.ranges[vm.name], o))
    vm.p.kill(); vm.p.wait()
    at = len(vm.log)
    vm.on()
    vm.up(at)
    vm.check(" 0.1.1," in vm.version(), "installed for good although the plug was pulled at once", vm.version())
    vm.wait("the new version works and will be kept", 30, at)
    o = vm.sh("update; ls /data/boot /data/boot/download")[1]
    vm.check("unfinished" not in o and ".deb" not in o and "system-0.1.1" in o, "nothing is left over", o)


def panics(vm):
    """A version that ends PID 1, on top of one that works."""
    vm.start()
    c, o = vm.sh("update install system", 60)
    at = vm.reboot()
    vm.up(at)
    vm.wait("the new version works and will be kept", 60, at)
    publish(vm.name, "0.1.2", "broken")
    c, o = vm.sh("update install system", 60)
    vm.check(c == 0, "the broken version passes the checks before installation", o)
    at = vm.reboot()
    vm.wait("Attempted to kill init", 60, at)
    s = vm.up(at)
    vm.check("The update did not work" in s and "Starting the previous version" in s and " 0.1.1," in vm.version(), "after a kernel panic the previous version is back by itself", s[-1500:])
    o = vm.sh("update")[1]
    vm.check("failed, unused: system 0.1.2" in o, "the failure is reported", o)
    vm.check("failed, went back: system 0.1.2" in vm.sh("update history")[1], "and kept in the history")
    c, o = vm.sh("update install -m", 60)
    vm.check(o.strip().endswith("done"), "the failed version is not installed again unasked", o)
    at = vm.reboot(); vm.up(at)
    vm.check(" 0.1.1," in vm.version(), "it stays with the working version", vm.version())


def dead_desktop(vm):
    """A version whose desktop does not stay up."""
    vm.start()
    vm.sh("update install system", 60)
    at = vm.reboot()
    vm.up(at)
    end = time.time() + 60
    while "the new version does not work" not in vm.log[at:] and time.time() < end:
        try:
            # The restart may come at any moment, also in the middle of a command.
            if m := re.search(r"(\d+) [^\n]*amros desktop", vm.sh("ps", 5)[1]):
                vm.ser.sendall(f"kill -9 {m[1]}\r".encode())
            vm.wait("the new version does not work", 4, at)
        except Failed:
            pass
    vm.wait("restarting with the previous one", 5, at)
    s = vm.up(vm.log.index("restarting with the previous one", at))
    vm.check(" 0.1.0," in vm.version(), "a version without a working desktop is given up", s[-1500:])


def window(vm):
    """The same through the Settings window: check, install with a pause and a resume, and the boot menu afterwards."""
    vm.start()
    time.sleep(1)
    x, y = 266, 104 + 38  # where the contents of the first window are
    main = lambda wait: (vm.click(x + 250, y + 368), time.sleep(wait))
    vm.click(640 - 198 + 6 * 58 + 25, 755); time.sleep(1); vm.click(x + 60, y + 194); time.sleep(11)  # it looks by itself
    vm.shot("1-found")
    # Leave the kernel out: its package is large and comes from the real server.
    if "kernel" in vm.sh("update check")[1].split("available:", 1)[-1]:
        vm.click(x + 300, y + 212)
    Server.faults[vm.name] = [("stall", 350000)]
    main(4)
    vm.shot("2-downloading")
    vm.check("update worker" in vm.sh("ps")[1], "the window starts it in the background", vm.sh("ps")[1])
    main(3)  # pause
    vm.shot("3-paused")
    o = vm.sh("update")[1]
    vm.check("unfinished:" in o and "update worker" not in vm.sh("ps")[1], "pause keeps what is there", o)
    main(6)  # resume
    vm.shot("4-installed")
    vm.check("after restart:  system 0.1.1" in vm.sh("update")[1] and Server.ranges.get(vm.name) == [0, 5 << 16], "resume from the window installs it", (Server.ranges.get(vm.name), vm.sh("cat /run/update/log")[1]))
    o = vm.sh("update history; log changes")[1]
    vm.check("installed: system 0.1.1; by budi" in o and "UTC  budi  update installed: system 0.1.1" in o, "it is written down whose window that was", o)
    at = vm.reboot()
    vm.up(at)
    time.sleep(1)
    vm.shot("5-notice")
    vm.wait("the new version works and will be kept", 30, at)
    # A key during the start brings up the menu; 3 is the version in the image.
    at = vm.reboot()
    end = time.time() + 40
    while "Press a number" not in vm.log[at:] and time.time() < end:
        vm.qmp("send-key", keys=[{"type": "qcode", "data": "spc"}])
        try:
            vm.wait("Press a number", 0.2, at)
        except Failed:
            pass
    s = vm.log[at:]
    vm.qmp("send-key", keys=[{"type": "qcode", "data": "3"}])
    vm.up(at)
    vm.check("Installed: system 0.1.1" in s and " 0.1.0," in vm.version(), "the boot menu starts the built-in version", s[-600:])


SCENARIOS = {"window": window, "normal": normal, "powercut": powercut, "panics": panics, "dead_desktop": dead_desktop}


def play(name):
    vm = None
    t = time.time()
    try:
        publish(name, "0.1.1", "0.1.1", "patch")
        vm = VM(name)
        SCENARIOS[name](vm)
        res = vm.results
    except Exception as e:
        res = (vm.results if vm else []) + [(False, f"{name}: stopped", repr(e) if not isinstance(e, Failed) else str(e))]
    finally:
        if vm:
            if vm.p.poll() is None:
                vm.p.kill()
            with open(f"{LOGS}/{name}.log", "w") as f:
                f.write(vm.log)
    return res, time.time() - t


LOGS = os.environ.get("LOGS") or tempfile.mkdtemp(prefix="sigeros-update-logs-")
bad = False
try:
    t = time.time()
    build()
    print(f"built in {time.time() - t:.0f}s; logs in {LOGS}", flush=True)
    srv = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Server)
    PORT = srv.server_port
    threading.Thread(target=srv.serve_forever, daemon=True).start()
    names = sys.argv[2:] or list(SCENARIOS)
    prepare()
    # Two machines at a time: each needs half a gigabyte of memory.
    with concurrent.futures.ThreadPoolExecutor(2) as ex:
        for res, secs in ex.map(play, names):
            for ok, what, detail in res:
                bad |= not ok
                print(("ok    " if ok else "FAIL  ") + what + (f"\n{detail}" if detail else ""), flush=True)
            print(f"      ({secs:.0f}s)", flush=True)
finally:
    shutil.rmtree(TMP)
sys.exit(bad)
