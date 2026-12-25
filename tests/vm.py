#!/usr/bin/env python3
"""Boot build/amrbianos-test.img in QEMU and use it: serial shell, mouse, keyboard, disk, network.
That image is the normal one plus a serial console:
  ./build.sh vm "loglevel=4 console=tty0 console=ttyAMA0 panic=10" && mv build/amrbianos-vm.img build/amrbianos-test.img
Pictures go to the directory given as the first argument. With "kernel" as the second argument it tests
kernel updates instead, which downloads about 90 MB."""
import json, os, re, shutil, socket, struct, subprocess, sys, tempfile, time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUT = sys.argv[1] if len(sys.argv) > 1 else tempfile.mkdtemp(prefix="amr-shots-")
TMP = tempfile.mkdtemp(prefix="amr-vm-")
DISK = f"{TMP}/disk.img"
W, H = 1280, 800
FW = next(p for p in ("/opt/homebrew/share/qemu/edk2-aarch64-code.fd", "/usr/local/share/qemu/edk2-aarch64-code.fd", "/usr/share/AAVMF/AAVMF_CODE.fd") if os.path.exists(p))
MAC = sys.platform == "darwin"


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


class VM:
    def __init__(self):
        for n in ("ser", "qmp", "vnc"):
            if os.path.exists(f"{TMP}/{n}"):
                os.unlink(f"{TMP}/{n}")
        self.t0 = time.time()
        self.p = subprocess.Popen(["qemu-system-aarch64", "-M", "virt", "-accel", "hvf" if MAC else "tcg", "-cpu", "host" if MAC else "max", "-smp", "2", "-m", "512",
            "-bios", FW, "-drive", f"file={DISK},format=raw,if=virtio", "-nic", "user,model=virtio-net-pci", "-device", f"virtio-gpu-pci,xres={W},yres={H}",
            "-device", "qemu-xhci", "-device", "usb-kbd", "-device", "usb-tablet", "-display", "none", "-vnc", f"unix:{TMP}/vnc",
            "-serial", f"unix:{TMP}/ser,server=on,wait=off", "-qmp", f"unix:{TMP}/qmp,server=on,wait=off"])
        self.ser, q = connect(f"{TMP}/ser"), connect(f"{TMP}/qmp")
        self.ser.settimeout(0.2)
        self.log = ""
        self.q = q.makefile("rw")
        self.q.readline()
        self.qmp("qmp_capabilities")

    def qmp(self, cmd, **a):
        self.q.write(json.dumps({"execute": cmd, "arguments": a}) + "\n")
        self.q.flush()
        while True:
            r = json.loads(self.q.readline())
            if "error" in r:
                raise RuntimeError(r)
            if "return" in r:
                return r["return"]

    def pump(self):
        try:
            self.log += self.ser.recv(65536).decode("utf8", "replace")
        except TimeoutError:
            pass

    def wait(self, pat, secs=25, start=0):
        end = time.time() + secs
        while True:
            m = re.search(pat, self.log[start:])
            if m:
                return m
            if time.time() > end or self.p.poll() is not None:
                print(self.log[-6000:])
                raise SystemExit(f"FAIL: never saw {pat!r}")
            self.pump()

    def sh(self, cmd, secs=25):
        """Run a command in the serial shell; the marker is split so that its echo does not count."""
        at = len(self.log)
        self.ser.sendall(f"{cmd}; echo EN''D$?\r".encode())
        m = self.wait(r"(?s)END(\d+)\r?\n", secs, at)
        body = re.sub(r"\x1b\[[0-9;?]*[a-zA-Z]", "", self.log[at:at + m.start()])
        return int(m[1]), body.split("\n", 1)[1].replace("\r", "") if "\n" in body else ""

    def input(self, *ev):
        self.qmp("input-send-event", events=list(ev))

    def move(self, x, y):
        self.input({"type": "abs", "data": {"axis": "x", "value": x * 32767 // (W - 1)}}, {"type": "abs", "data": {"axis": "y", "value": y * 32767 // (H - 1)}})
        time.sleep(0.05)

    def btn(self, down):
        self.input({"type": "btn", "data": {"button": "left", "down": down}})
        time.sleep(0.05)

    def click(self, x, y):
        self.move(x, y); self.btn(True); self.btn(False)

    def key(self, *names):
        for d in (True, False):
            for n in names if d else reversed(names):
                self.input({"type": "key", "data": {"down": d, "key": {"type": "qcode", "data": n}}})
        time.sleep(0.02)

    def type(self, s):
        names = {" ": "spc", "\n": "ret", ".": "dot", "-": "minus", "/": "slash"}
        for c in s:
            self.key(*(["shift", c.lower()] if c.isupper() else [names.get(c, c)]))

    def resize(self, w, h):
        """Ask for another screen size, as a window that is being resized does."""
        s = connect(f"{TMP}/vnc")
        f = s.makefile("rb")
        f.read(12); s.sendall(b"RFB 003.008\n")
        f.read(f.read(1)[0]); s.sendall(b"\x01"); f.read(4)
        s.sendall(b"\x01"); n = struct.unpack(">20xI", f.read(24))[0]; f.read(n)
        s.sendall(struct.pack(">BxHii", 2, 2, 0, -308))
        s.sendall(struct.pack(">BxHHBxIHHHHI", 251, w, h, 1, 0, 0, 0, w, h, 0))
        self.vnc = s, f  # the size is dropped again if the viewer leaves

    def shot(self, name):
        time.sleep(0.5)
        self.qmp("screendump", filename=f"{OUT}/{name}.png", format="png")

    def off(self):
        self.p.wait(20)
        while True:
            try:
                d = self.ser.recv(65536)
            except OSError:
                break
            if not d:
                break
            self.log += d.decode("utf8", "replace")


def check(ok, what, detail=""):
    print(("ok    " if ok else "FAIL  ") + what + (f"  {detail}" if detail else ""))
    if not ok:
        global failed
        failed = True


def kernel_updates():
    global vm
    new = r"7\.\d+\.\d+-edge-arm64"
    up = lambda at: (vm.wait(r"init: ready", 40, at), vm.wait(r"\$\x1b\[0m ", 20, at + vm.log[at:].index("init: ready")))
    def restart():
        at = len(vm.log); vm.ser.sendall(b"reboot\r"); up(at)
        return at
    def power_cut():
        global vm
        vm.p.kill(); vm.p.wait(); vm = VM()
    vm = VM(); up(0)
    old = vm.sh("uname -r")[1].strip().split("\n")[-1]
    vm.wait(r"net: \w+ has 10\.0\.2\.15")
    c, o = vm.sh("kernel check edge", 60); check(c == 0 and "available: 7." in o, "a newer kernel is found", o.strip().split("\n")[-1])
    t = time.time(); c, o = vm.sh("kernel update edge", 300); check(c == 0 and "is installed" in o, "it installs", f"{time.time() - t:.0f}s")
    check("after restart: 7." in vm.sh("kernel")[1], "it waits for a restart")
    vm.sh("cp /data/boot/state /data/boot/fresh; echo simpan > /home/tetap.txt")
    at = restart(); got = vm.sh("uname -r")[1]
    check(bool(re.search(new, got)), "the new kernel runs", got.strip().split("\n")[-1])
    vm.wait(r"desktop: 1280x800 ready", 20, at); vm.wait(r"net: \w+ has 10\.0\.2\.15", 20, at)
    check("simpan" in vm.sh("cat /home/tetap.txt")[1], "screen, network and files work with it")
    check(not re.search(r"\nmodule \w+: ", vm.log[at:]) and "virtio_gpu" in vm.sh("lsmod")[1] and vm.sh("dmesg | grep disagrees")[0] == 1, "its own drivers are loaded")
    vm.shot("kernel-new")
    vm.wait(r"the new kernel works", 30, at); check(vm.sh("head -c 4 /data/boot/state")[1].startswith("good") or "good" in vm.sh("cat /data/boot/state")[1], "it is confirmed after a while")
    restart(); check(bool(re.search(new, vm.sh("uname -r")[1])), "it is used again at the next start")
    # A new kernel that never gets as far as a working desktop: cut the power before it is confirmed.
    vm.sh("cp /data/boot/fresh /data/boot/state; sync"); at = len(vm.log); vm.ser.sendall(b"reboot\r"); vm.wait(r"init: ready", 40, at)
    power_cut(); up(0); got = vm.sh("uname -r")[1]
    check(old in got, "a kernel that failed is replaced by the built-in one", old); check("failed to start" in vm.sh("kernel")[1], "and reported")
    restart(); check(old in vm.sh("uname -r")[1], "and not tried again")
    # Damage on the disk must not stop the computer from starting either.
    vm.sh("cp /data/boot/fresh /data/boot/state; echo x >> /data/boot/drivers-7*; echo x > /data/boot/kernel-7*; sync")
    restart(); check(old in vm.sh("uname -r")[1], "a damaged kernel file is passed over")
    vm.sh("echo nonsense > /data/boot/state; sync"); restart(); check(old in vm.sh("uname -r")[1], "a damaged state file is passed over")
    c, o = vm.sh("kernel rollback"); check(c == 0, "rollback")
    vm.sh("poweroff"); vm.off(); check(vm.p.returncode == 0, "power off")


failed = False
vm = None
try:
    shutil.copy(f"{ROOT}/build/amrbianos-test.img", DISK)
    os.truncate(DISK, 1 << 30)
    if "kernel" in sys.argv[2:]:
        kernel_updates()
        sys.exit(failed)
    vm = VM()
    vm.wait(r"desktop: 1280x800 ready")
    print(f"      desktop ready {time.time() - vm.t0:.1f}s after power-on (firmware included)")
    vm.wait(r"init: ready"); vm.wait(r"\$\x1b\[0m ")
    time.sleep(1.5)
    vm.shot("vm-1-boot")
    c, o = vm.sh("df"); m = re.search(r"/dev/vda2\s+(\S+ \S+)", o)
    check(bool(m) and "/home" in o and float(m[1].split()[0]) > 900, "data partition grew to fill the disk", m[1] if m else o)
    c, o = vm.sh("free"); print("      " + " ".join(o.split()[:6]))
    c, o = vm.sh("ps"); check("amros netd" in o and "amros desktop" in o, "services run")
    c, o = vm.sh("cat /proc/uptime; dmesg | grep -i 'error' | head -n 5"); print("      uptime " + o.replace("\n", " | "))
    vm.wait(r"net: \w+ has 10\.0\.2\.15"); check(True, "DHCP lease")
    c, o = vm.sh("cat /etc/resolv.conf; ip"); check("nameserver 10.0.2.3" in o and "10.0.2.15/24" in o, "resolver and address set")
    c, o = vm.sh("wget http://example.com/ -O /tmp/x && grep -c Example /tmp/x", 40); check(c == 0, "DNS and HTTP out", o.strip().replace("\n", " | "))
    # Terminal from the dock (second icon), typed at with the virtual keyboard.
    dock = lambda i: (W // 2 - 169 + i * 58 + 25, H - 45)
    vm.click(*dock(1)); time.sleep(0.8)
    vm.type("ls -l /\n"); time.sleep(0.4); vm.type("uname -a\n")
    vm.type("touch Dokumen/dari-terminal.txt\n"); time.sleep(0.5)
    vm.move(640, 400); vm.shot("vm-2-terminal")
    c, o = vm.sh("ls /home/Dokumen"); check("dari-terminal.txt" in o, "keyboard reaches the terminal")
    vm.click(*dock(4)); time.sleep(2.5); vm.move(640, 300); vm.shot("vm-3-monitor")
    vm.click(*dock(5)); time.sleep(0.8); vm.shot("vm-4-settings")
    # The settings window is at 354,156 here. Kernel page: look for a newer one. Language page: English.
    vm.click(414, 388); time.sleep(1.5); vm.click(634, 511); time.sleep(8); vm.shot("vm-4-kernel")
    vm.click(414, 354); time.sleep(0.5); vm.click(852, 286); time.sleep(1); vm.shot("vm-4-language")
    check("language=en" in vm.sh("cat /home/.config/desktop.conf")[1], "language is changed and kept")
    vm.key("meta_l", "spc"); time.sleep(0.4); vm.type("dari"); vm.shot("vm-5-launcher"); vm.key("esc")
    # The window changes size while programs are open. Sizes too fine to read are halved.
    for (w, h), (gw, gh) in (((1728, 1080), (1728, 1080)), ((2944, 1912), (1472, 956)), ((W, H), (W, H))):
        at = len(vm.log); vm.resize(w, h)
        vm.wait(rf"desktop: {gw}x{gh} resized", 10, at); vm.shot(f"vm-size-{gw}x{gh}")
        with open(f"{OUT}/vm-size-{gw}x{gh}.png", "rb") as f:
            check(struct.unpack(">16xII", f.read(24)) == (gw, gh), f"screen follows a {w}x{h} window", f"{gw}x{gh}")
    # The desktop is restarted if it dies.
    c, o = vm.sh("ps | grep 'amros desktop'"); at = len(vm.log); vm.sh("kill -9 " + re.search(r"(\d+) .*/amros desktop", o)[1])
    vm.wait(r"desktop: 1280x800 ready", 15, at); check(True, "desktop comes back after a crash")
    vm.sh("echo simpan > /home/tetap.txt")
    # Shut down through the menu: chip, last item, confirm.
    time.sleep(1); vm.click(27, 12); time.sleep(0.3); vm.click(60, 161); vm.shot("vm-6-shutdown"); vm.key("ret")
    vm.off(); check(vm.p.returncode == 0, "power off from the menu")
    vm = VM()
    vm.wait(r"init: ready"); vm.wait(r"\$\x1b\[0m ")
    c, o = vm.sh("cat /home/tetap.txt; ls /home/Dokumen"); check("simpan" in o and "dari-terminal.txt" in o, "files survive a restart")
    check("not properly unmounted" not in vm.sh("dmesg")[1], "disk was cleanly unmounted")
    vm.sh("poweroff"); vm.off(); check(vm.p.returncode == 0, "power off from the shell")
finally:
    if vm and vm.p.poll() is None:
        vm.p.kill()
    shutil.rmtree(TMP)
print("pictures in", OUT)
sys.exit(failed)
