#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
# SPDX-License-Identifier: MIT

"""Boot build/sigeros-test.img in QEMU and use it: wizard, accounts, serial shell, mouse, keyboard, disk, network, sharing.
That image is the normal one plus a serial console:
  ./build.sh vm "loglevel=4 console=tty0 console=ttyAMA0 panic=10" && mv build/sigeros-vm.img build/sigeros-test.img
Pictures go to the directory given as the first argument. After it, name scenarios to run only those: fresh, session,
upgrade, packages, memory, clock and off (the two screen savers), and kernel, which is left out otherwise because it downloads about
90 MB. They run at the same time, half a gigabyte of memory each; on a busy computer name one or two."""
import io, json, os, re, shutil, socket, struct, subprocess, sys, tarfile, tempfile, threading, time, traceback

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUT = sys.argv[1] if len(sys.argv) > 1 else tempfile.mkdtemp(prefix="amr-shots-")
os.makedirs(OUT, exist_ok=True)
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
    def __init__(self, dir, forward=""):
        """`forward` opens ports of this computer that lead into the machine, in the words of QEMU's -nic."""
        self.dir = dir
        for n in ("ser", "qmp", "vnc"):
            if os.path.exists(f"{dir}/{n}"):
                os.unlink(f"{dir}/{n}")
        self.t0 = time.time()
        self.p = subprocess.Popen(["qemu-system-aarch64", "-M", "virt", "-accel", "hvf" if MAC else "tcg", "-cpu", "host" if MAC else "max", "-smp", "2", "-m", "512",
            "-bios", FW, "-drive", f"file={dir}/disk.img,format=raw,if=virtio", "-nic", "user,model=virtio-net-pci" + forward, "-device", f"virtio-gpu-pci,xres={W},yres={H}",
            "-device", "qemu-xhci", "-device", "usb-kbd,id=kbd1", "-device", "usb-tablet", "-display", "none", "-vnc", f"unix:{self.dir}/vnc",
            "-serial", f"unix:{self.dir}/ser,server=on,wait=off", "-qmp", f"unix:{self.dir}/qmp,server=on,wait=off"])
        self.ser, q = connect(f"{self.dir}/ser"), connect(f"{self.dir}/qmp")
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
                raise RuntimeError(f"never saw {pat!r} in:\n{self.log[-4000:]}")
            self.pump()

    def sh(self, cmd, secs=25):
        """Run a command in the serial shell; the marker is split so that its echo does not count."""
        at = len(self.log)
        self.ser.sendall(f"{cmd}; echo EN''D$?\r".encode())
        m = self.wait(r"(?s)END(\d+)\r?\n", secs, at)
        body = re.sub(r"\x1b\[[0-9;?]*[a-zA-Z]", "", self.log[at:at + m.start()])
        return int(m[1]), body.split("\n", 1)[1].replace("\r", "") if "\n" in body else ""

    def logged(self, what, *lines):
        """Check that each of these ("who  what") is a line of the log; returns the log."""
        o = self.sh("log -n 500")[1]
        no = [l for l in lines if not re.search(rf"(?m)^\d{{4}}-\d\d-\d\d \d\d:\d\d:\d\d UTC  {re.escape(l)}$", o)]
        check(not no, what, f"missing: {no}\n{o}" if no else "")
        return o

    def poweroff(self):
        """The shell is stopped along with everything else, so there is no marker to wait for."""
        self.ser.sendall(b"poweroff\r"); self.off()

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
        names = {" ": "spc", "\n": "ret", "\t": "tab", ".": "dot", "-": "minus", "/": "slash"}
        for c in s:
            self.key(*(["shift", "semicolon" if c == ":" else c.lower()] if c.isupper() or c == ":" else [names.get(c, c)]))

    def resize(self, w, h):
        """Ask for another screen size, as a window that is being resized does."""
        s = connect(f"{self.dir}/vnc")
        f = s.makefile("rb")
        f.read(12); s.sendall(b"RFB 003.008\n")
        f.read(f.read(1)[0]); s.sendall(b"\x01"); f.read(4)
        s.sendall(b"\x01"); n = struct.unpack(">20xI", f.read(24))[0]; f.read(n)
        s.sendall(struct.pack(">BxHii", 2, 2, 0, -308))
        s.sendall(struct.pack(">BxHHBxIHHHHI", 251, w, h, 1, 0, 0, 0, w, h, 0))
        self.vnc = s, f  # the size is dropped again if the viewer leaves

    def desktop(self):
        return re.search(r"(\d+) .*/amros desktop", self.sh("ps | grep 'amros desktop'")[1])[1]

    def cost(self, pid, secs):
        """What a process uses in so many seconds: milliseconds of processor time, how often it wakes up, and kB of memory more than before."""
        def read():
            o = self.sh(f"cat /proc/{pid}/schedstat /proc/{pid}/status")[1]
            return int(o.split()[0]) / 1e6, int(re.search(r"\nvoluntary_ctxt_switches:\s+(\d+)", o)[1]), int(re.search(r"VmRSS:\s+(\d+)", o)[1])
        a = read(); time.sleep(secs); b = read()
        return tuple(y - x for x, y in zip(a, b))

    def shot(self, name):
        time.sleep(0.5)
        self.qmp("screendump", filename=f"{OUT}/{name}.png", format="png")

    def answer(self, pat, s, secs=25, start=0):
        """Wait for a question on the serial line and answer it; returns where the answer begins in the log."""
        m = self.wait(pat, secs, start)
        time.sleep(0.1)
        self.ser.sendall(f"{s}\r".encode())
        return start + m.end()

    def login(self, name, password, root=False):
        """Log in on the serial line, and become root there if asked to."""
        at = self.answer(r"login: ", name, 40, self.log.rfind("SigerOS on") if "SigerOS on" in self.log else 0)
        at = self.answer(r"Password: ", password, 10, at)
        self.wait(r"\$\x1b\[0m ", 20, at)
        if root:
            at = len(self.log)
            self.ser.sendall(b"sudo -s\r")
            at = self.answer(r"Password of \w+: ", password, 10, at)
            self.wait(r"#\x1b\[0m ", 10, at)

    def console(self, host, full, password):
        """Answer the questions of the first start on the serial line."""
        at = 0
        for q, a in ((r"Computer name \[.*?\]: ", host), (r"UTC \[7\]: ", ""), (r"full name: ", full), (r"User name \[\w+\]: ", ""), (r"New password: ", password), (r"Repeat it: ", password)):
            at = self.answer(q, a, 25, at)

    def wizard(self):
        """Go through the wizard on the screen with the keyboard."""
        self.key("ret"); self.key("ret")
        self.type("Budi Santoso\n\nrahasia\nrahasia\n")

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


failed = False


def fresh(dir):
    """A new computer, from the wizard to the second start."""
    vm = VM(dir)
    try:
        vm.wait(r"desktop: 1280x800 ready")
        print(f"      desktop ready {time.time() - vm.t0:.1f}s after power-on (firmware included)")
        vm.wait(r"init: ready"); time.sleep(1.5)
        vm.shot("vm-0-wizard")
        # Someone begins to answer the same questions on the console; the account made on the screen settles them.
        vm.answer(r"Computer name \[.*?\]: ", "")
        vm.wizard(); vm.shot("vm-0-wizard-look"); vm.key("ret")
        time.sleep(1.5); vm.shot("vm-1-boot")
        vm.answer(r"UTC \[7\]: ", ""); vm.answer(r"full name: ", "x"); vm.answer(r"User name \[x\]: ", ""); vm.answer(r"New password: ", "abcdef"); vm.answer(r"Repeat it: ", "abcdef")
        vm.wait(r"only administrators may do that"); check(True, "the wizard cannot be run twice")
        vm.login("budi", "rahasia", root=True)
        c, o = vm.sh("cat /etc/passwd /etc/group"); check("budi:x:1000:1000:Budi Santoso:/home/budi:/bin/sh" in o and "sudo:x:27:budi" in o and "x:x:" not in o, "the wizard made the account")
        c, o = vm.sh("ps | grep 'amros desktop'"); pid = re.search(r"(\d+) .*/amros desktop", o)[1]
        c, o = vm.sh(f"grep Uid /proc/{pid}/status"); check(o.split() == ["Uid:"] + ["1000"] * 4, "the desktop runs as the user", o.strip())
        c, o = vm.sh("df"); m = re.search(r"/dev/vda2\s+(\S+ \S+)", o)
        check(bool(m) and "/home/budi" in o and float(m[1].split()[0]) > 900, "data partition grew to fill the disk", m[1] if m else o)
        c, o = vm.sh("free"); print("      " + " ".join(o.split()[:6]))
        c, o = vm.sh("ps"); check(all(f"amros {n}" in o for n in ("netd", "desktop", "inputd")), "services run")
        vm.wait(r"net: \w+ has 10\.0\.2\.15"); check(True, "DHCP lease")
        c, o = vm.sh("cat /etc/resolv.conf; ip"); check("nameserver 10.0.2.3" in o and "10.0.2.15/24" in o, "resolver and address set")
        c, o = vm.sh("wget http://example.com/ -O /tmp/x && grep -c Example /tmp/x", 40); check(c == 0, "DNS and HTTP out", o.strip().replace("\n", " | "))

        # What one user can do to another, and to the system.
        vm.sh("echo kopi-susu | useradd -P -c 'Sari Dewi' sari; echo rahasia-budi > /home/budi/pribadi.txt")
        c, o = vm.sh("su sari -c 'id; cat /home/budi/pribadi.txt; ls /data; cat /etc/shadow; kill 1; useradd x; kernel rollback; id -un; echo kopi-susu | sudo -S id; touch ~/punya-sari; ls -l /home'")
        check("uid=1001(sari) gid=1001(sari) groups=1001(sari)" in o and "rahasia-budi" not in o and o.count("denied") == 3 and "not permitted" in o and o.count("only administrators") == 3 and "\nsari\n" in o and "uid=0" not in o, "an ordinary user is kept to their own files", "" if "denied" in o else o)
        c, o = vm.sh("ls /data/home/sari"); check("punya-sari" in o, "their files are on the data partition")
        c, o = vm.sh("su sari -c 'ping 10.0.2.2'"); check("answered" in o, "ping works without root")

        c, o = vm.sh("su sari -c 'log; cat /data/log/logins'"); check("only administrators" in o and "denied" in o and "UTC" not in o, "an ordinary user cannot read the log", o.strip().replace("\n", " | "))
        c, o = vm.sh("su budi -c 'log logins -n 1'"); check(c == 0 and o.count("UTC") == 1, "an administrator can", o.strip())
        vm.sh("usermod --autologin yes budi; userdel -r sari"); c, o = vm.sh("id sari; ls /home /data/home"); check("no such user" in o and "sari\n" not in o and "budi" in o, "an account and its files can be deleted", o.strip().replace("\n", " | "))
        vm.logged("the log says who did all this", "budi  added the account budi, the first one", "budi  logged in on the screen", "budi  logged in on /dev/ttyAMA0", "budi  sudo sh as root", "budi  added the account sari",
                  "sari  not an administrator, refused: sudo", "budi  budi is logged in without a password when the computer starts", "budi  removed the account sari and its files")
        vm.poweroff(); check(vm.p.returncode == 0, "power off from the shell")

        vm = VM(dir)
        vm.wait(r"desktop: 1280x800 ready")
        # The password typed as a name, then a wrong password.
        at = vm.answer(r"login: ", "rahasia", 40); at = vm.answer(r"Password: ", "rahasia", 10, at); vm.wait(r"wrong password", 10, at)
        at = vm.answer(r"login: ", "budi", 10, at); at = vm.answer(r"Password: ", "salah1234", 10, at); vm.wait(r"wrong password\s+SigerOS on", 10, at)
        vm.login("budi", "rahasia", root=True)
        o = vm.logged("the log is there after a restart", "budi  added the account budi, the first one", "(unknown)  wrong password on /dev/ttyAMA0", "budi  wrong password on /dev/ttyAMA0", "budi  logged in on the screen without a password")
        check("rahasia" not in o and "salah1234" not in o, "there is no password in it")
        c, o = vm.sh("cat /home/budi/pribadi.txt /etc/hostname"); check("rahasia-budi" in o and "sigeros" in o, "files and accounts survive a restart")
        c, o = vm.sh("ps | grep 'amros desktop'"); pid = re.search(r"(\d+) .*/amros desktop", o)[1]
        check("1000" in vm.sh(f"grep Uid /proc/{pid}/status")[1], "automatic login"); vm.shot("vm-8-automatic")
        check("not properly unmounted" not in vm.sh("dmesg")[1], "disk was cleanly unmounted")
        # Shut down through the menu: chip, last item, confirm.
        vm.click(27, 12); time.sleep(0.3); vm.click(60, 221); vm.shot("vm-9-shutdown"); vm.key("ret")
        vm.off(); check(vm.p.returncode == 0, "power off from the menu")
    finally:
        vm.p.kill()


def dock_of(vm):
    """Where the icons of the dock are. Programs from packages come after the seven of the system."""
    icons = 7 + int(vm.sh("ls /usr/share/applications | grep -c desktop")[1].split()[-1])
    return lambda i: (W // 2 - icons * 29 + 5 + i * 58 + 25, H - 45)


def session(dir):
    """Using the desktop, locking it, and logging in and out."""
    vm = VM(dir)
    try:
        vm.console("sigeros", "Budi Santoso", "rahasia"); vm.login("budi", "rahasia", root=True)
        vm.sh("echo kopi-susu | useradd -P -c 'Sari Dewi' sari")
        # The wizard notices within a minute that it is no longer needed; starting the desktop again is quicker.
        c, o = vm.sh("ps | grep 'amros desktop'"); at = len(vm.log); vm.sh("kill " + re.search(r"(\d+) .*/amros desktop", o)[1])
        vm.wait(r"desktop: 1280x800 ready", 15, at); time.sleep(1); vm.type("rahasia\n"); time.sleep(2)
        c, o = vm.sh("ps | grep 'amros desktop'"); pid = re.search(r"(\d+) .*/amros desktop", o)[1]
        check("1000" in vm.sh(f"grep Uid /proc/{pid}/status")[1], "logging in on the screen")

        # Terminal from the dock (second icon), typed at with the virtual keyboard.
        dock = dock_of(vm)
        vm.click(*dock(1)); time.sleep(0.8)
        vm.type("ls -l /\n"); time.sleep(0.4); vm.type("id\n")
        vm.type("touch Dokumen/dari-terminal.txt\n"); time.sleep(0.5)
        vm.move(640, 400); vm.shot("vm-2-terminal")
        c, o = vm.sh("ls /home/budi/Dokumen"); check("dari-terminal.txt" in o, "keyboard reaches the terminal")
        # Another keyboard: the desktop may not open it itself any more.
        vm.qmp("device_del", id="kbd1"); time.sleep(1.5); vm.qmp("device_add", driver="usb-kbd", id="kbd2"); time.sleep(2.5)
        vm.type("touch kibor-baru\n"); time.sleep(0.5)
        c, o = vm.sh("ls /home/budi"); check("kibor-baru" in o, "a keyboard plugged in later works")

        # Locked: typing gets nowhere until the password is right.
        vm.key("meta_l", "l"); time.sleep(0.5); vm.type("touch bocor\n"); time.sleep(2.2); vm.shot("vm-3-locked")
        vm.type("rahasia\n"); time.sleep(1.5); vm.type("touch terbuka\n"); time.sleep(0.5)
        c, o = vm.sh("ls /home/budi"); check("bocor" not in o and "terbuka" in o, "the lock holds, and opens with the password")
        # The settings window is at 336,132 here. Updates page: it opens with what root knows. Language page.
        vm.click(*dock(6)); time.sleep(0.8); vm.click(396, 400); time.sleep(0.6); vm.shot("vm-4-users")
        vm.click(396, 366); time.sleep(1.5); vm.shot("vm-4-updates")
        vm.click(396, 332); time.sleep(0.5); vm.shot("vm-4-language")
        vm.key("meta_l", "spc"); time.sleep(0.4); vm.type("dari"); vm.shot("vm-5-launcher"); vm.key("esc")
        # The window changes size while programs are open. Sizes too fine to read are halved.
        for (w, h), (gw, gh) in (((1728, 1080), (1728, 1080)), ((2944, 1912), (1472, 956)), ((W, H), (W, H))):
            at = len(vm.log); vm.resize(w, h)
            vm.wait(rf"desktop: {gw}x{gh} resized", 10, at); vm.shot(f"vm-size-{gw}x{gh}")
            with open(f"{OUT}/vm-size-{gw}x{gh}.png", "rb") as f:
                check(struct.unpack(">16xII", f.read(24)) == (gw, gh), f"screen follows a {w}x{h} window", f"{gw}x{gh}")
        # The desktop is restarted if it dies, and then wants the password.
        at = len(vm.log); vm.sh(f"kill -9 {pid}")
        vm.wait(r"desktop: 1280x800 ready", 15, at); check(True, "desktop comes back after a crash")
        time.sleep(1); vm.shot("vm-6-login")
        vm.key("down"); vm.type("kopi-susu\n"); time.sleep(2)
        c, o = vm.sh("ps | grep 'amros desktop'"); pid = re.search(r"(\d+) .*/amros desktop", o)[1]
        c, o = vm.sh(f"grep Uid /proc/{pid}/status"); check("1001" in o, "the other user can log in on the screen", o.strip())
        vm.logged("the log says who was at the screen", "budi  logged in on the screen", "budi  wrong password on the lock screen", "budi  unlocked the screen", "sari  logged in on the screen")
        # Log out through the menu, and from the login screen power off.
        at = len(vm.log); vm.click(27, 12); time.sleep(0.3); vm.click(60, 160); vm.shot("vm-7-logout"); vm.key("ret")
        vm.wait(r"desktop: 1280x800 ready", 15, at); check(True, "log out leads back to the login screen")
        time.sleep(1)  # keyboards are opened just after the first picture
        vm.key("tab"); vm.key("tab"); vm.key("tab"); vm.key("ret")
        vm.off(); check(vm.p.returncode == 0, "power off from the login screen")
    finally:
        vm.p.kill()


def free_port():
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


def sharing(dir):
    """Two computers: one shares its folder and its screen, the other opens both. Each sees the other as 10.0.2.2."""
    files, screen = free_port(), free_port()
    os.mkdir(f"{dir}/b"); shutil.copy(f"{dir}/disk.img", f"{dir}/b/disk.img"); os.truncate(f"{dir}/b/disk.img", 1 << 30)
    a, b = VM(dir, f",hostfwd=tcp:127.0.0.1:{files}-:445,hostfwd=tcp:127.0.0.1:{screen}-:5900"), VM(f"{dir}/b")
    try:
        for vm in (a, b):
            vm.console("sigeros", "Budi Santoso", "rahasia"); vm.login("budi", "rahasia", root=True)
            c, o = vm.sh("ps | grep 'amros desktop'"); at = len(vm.log); vm.sh("kill " + re.search(r"(\d+) .*/amros desktop", o)[1])
            vm.wait(r"desktop: 1280x800 ready", 15, at); time.sleep(1); vm.type("rahasia\n"); time.sleep(2)
            vm.wait(r"net: \w+ has 10\.0\.2\.15"); vm.click(*dock_of(vm)(5)); time.sleep(0.8)
        # The page Share, and its switches from the bottom up, because a card grows when it is switched on.
        a.click(356, 203); time.sleep(0.4); a.click(864, 319); time.sleep(0.4); a.click(864, 221)
        a.wait(r"smbd: sharing /home/budi/Publik", 15); a.wait(r"vncd: sharing the screen of budi", 15); a.shot("net-1-share")
        o = a.sh("cat /home/budi/.config/sharing.conf")[1]; key = dict(re.findall(r"(\w+)_password=(\w+)", o))
        check(len(set(key.values())) == 2 and all(len(k) == 8 for k in key.values()), "the folder and the screen get a password each")
        a.sh("echo halo > /home/budi/Publik/halo.txt; echo rahasia > /home/budi/pribadi.txt")

        # Somebody guesses at the password of the screen.
        with socket.create_connection(("127.0.0.1", screen), 10) as s:
            s.recv(12); s.sendall(b"RFB 003.008\n"); s.recv(2); s.sendall(b"\x02"); s.recv(16); s.sendall(bytes(16)); check(s.recv(4) == b"\0\0\0\1", "a wrong password does not show the screen")
        there = f"/net/budi/10.0.2.2:{files}/Publik"
        b.type(f"10.0.2.2:{files}\tbudi\tsalah1234\n"); time.sleep(2); b.shot("net-2-wrong")
        c, o = b.sh(f"echo salah1234 | su budi -c 'smb list 10.0.2.2:{files} -u budi'"); check(c == 10, "a wrong password is refused", o.strip())
        b.key("meta_l", "backspace"); b.type(key["files"] + "\n"); time.sleep(2); b.shot("net-3-shares")
        b.click(600, 443); time.sleep(2.5); b.shot("net-4-files")
        c, o = b.sh(f"su budi -c 'cat {there}/halo.txt; cp /bin/amros {there}/besar; cp {there}/besar /tmp/kembali'; ls {there}"); check("halo" in o and "besar" in o and "pribadi" not in o, "the shared folder opens, and only that one")
        size = lambda vm, p: re.search(r" (\d{6,}) ", vm.sh(f"ls -l {p}")[1])[1]
        check(size(b, "/bin | grep amros") == size(b, "/tmp | grep kembali") == size(a, "/home/budi/Publik | grep besar"), "a large file goes there and back")
        b.sh("echo kopi-susu | useradd -P -c Sari sari"); c, o = b.sh(f"su sari -c 'cat {there}/halo.txt; smb umount {there}'"); check("denied" in o and "not a network folder" in o, "it is closed to other users")

        b.click(*dock_of(b)(5)); time.sleep(0.8); b.key("meta_l", "backspace"); b.key("tab"); b.key("meta_l", "backspace"); b.type(f"10.0.2.2:{screen}")
        b.key("tab"); b.key("meta_l", "backspace"); b.key("tab"); b.key("meta_l", "backspace"); b.type(key["screen"]); b.click(784, 335)
        a.wait(r"vncd: 1 watching", 10); time.sleep(1.5); b.shot("net-5-screen")
        # The other screen is shown smaller, in a window. Its dock has as many icons as it has programs.
        x, y = dock_of(a)(1); a.key("meta_l", "w"); time.sleep(0.4); b.click(round(166 + x * 0.792), round(81 + y * 0.792)); time.sleep(1); b.type("touch Dari-jauh\n"); time.sleep(1); b.shot("net-6-used")
        check("Dari-jauh" in a.sh("ls /home/budi")[1], "mouse and keyboard work on the other screen")
        a.sh("echo screen=0 > /home/budi/.config/sharing.conf"); time.sleep(3); b.shot("net-7-ended")
        o = a.sh("cat /run/sharing-screen /run/sharing-files; ls /run")[1]; check(o.startswith("offoff") and not re.search(r"(?<!-)\bscreen\b", o), "switching it off ends the connection")

        at = len(b.log); b.click(27, 12); time.sleep(0.3); b.click(60, 160); b.key("ret"); b.wait(r"desktop: 1280x800 ready", 15, at); time.sleep(2.5)
        c, o = b.sh("grep /net/ /proc/mounts; ls /net; cat /run/session"); check(" cifs " not in o and "No such file" in o, "logging out closes the network folders")
        a.logged("the log says who came over the network", "10.0.2.2  wrong password for the shared screen of budi", "10.0.2.2  watches the shared screen of budi", "10.0.2.2  wrong password for the shared folder of budi", "10.0.2.2  opened the shared folder of budi")
        for vm in (a, b):
            vm.poweroff(); check(vm.p.returncode == 0, "power off")
    finally:
        a.p.kill(); b.p.kill()


def left_alone(dir, saver="clock"):
    """Nobody touches the computer for a minute: it locks itself, and what is on the screen then costs next to nothing."""
    vm = VM(dir)
    try:
        vm.console("sigeros", "Budi Santoso", "rahasia"); vm.login("budi", "rahasia", root=True)
        vm.sh(f"mkdir -p /home/budi/.config; echo idle_minutes=1 > /home/budi/.config/desktop.conf; echo screensaver={saver} >> /home/budi/.config/desktop.conf")
        at = len(vm.log); vm.sh("kill " + vm.desktop())
        vm.wait(r"desktop: 1280x800 ready", 15, at); time.sleep(1); vm.type("rahasia\n"); time.sleep(2)
        pid = vm.desktop()
        vm.click(*dock_of(vm)(1)); time.sleep(0.8); vm.type("id\n"); t = time.time()
        time.sleep(5); ms, wakes, _ = vm.cost(pid, 20); print(f"      {saver}: the desktop in 20 s before: {ms:.1f} ms, {wakes} wake-ups")
        time.sleep(max(0, 62 - (time.time() - t))); vm.shot(f"vm-rest-{saver}")
        secs = 62 if saver == "clock" else 20  # the clock changes once in that time
        ms, wakes, kb = vm.cost(pid, secs); vm.shot(f"vm-rest-{saver}-later")
        check(ms < 40 and wakes < 10 and kb < 100, f"{saver}: a computer that is left alone sleeps", f"in {secs} s: {ms:.1f} ms, {wakes} wake-ups, {kb:+} kB")
        # The key that brings the screen back is not part of the password.
        vm.key("x"); vm.shot(f"vm-rest-{saver}-back"); vm.type("rahasia\n"); time.sleep(1.5); vm.type("touch terbuka\n"); time.sleep(0.5)
        check("terbuka" in vm.sh("ls /home/budi")[1], f"{saver}: it was locked, and opens with the password"); vm.shot(f"vm-rest-{saver}-open")
        vm.poweroff()
    finally:
        vm.p.kill()


def screen_off(dir):
    left_alone(dir, "off")


def upgrade(dir):
    """A computer from before there were accounts, whose files lay in /data/home itself."""
    vm = VM(dir)
    try:
        vm.console("meja", "Lama", "salahsatu")
        vm.login("lama", "salahsatu", root=True)
        check(vm.sh("uname -a; cat /etc/hostname")[1].count("meja") == 2, "accounts can be set up from the serial console too")
        # Put the disk back into the old state.
        c, o = vm.sh("echo penting > /home/lama/Dokumen/lama.txt; mkdir /home/lama/.config; echo dark=1 > /home/lama/.config/desktop.conf; mv /data/home/lama /data/x && rm -r /data/home /data/etc && mv /data/x /data/home; ls /data/home; sync")
        check("Dokumen" in o, "old disk layout", o.strip().replace("\n", " "))
        vm.poweroff()
        vm = VM(dir)
        vm.wait(r"desktop: 1280x800 ready"); vm.wait(r"init: ready"); time.sleep(1.5); vm.shot("vm-upgrade")
        vm.wizard(); vm.key("ret")
        # The console turns to logging in by itself.
        vm.login("budi", "rahasia", root=True)
        c, o = vm.sh("cat /home/budi/Dokumen/lama.txt /home/budi/.config/desktop.conf; ls /data/home; ls /data"); check("penting" in o and "dark=1" in o and "home.old" not in o and o.count("budi") == 1, "old files belong to the first user", o.strip().replace("\n", " "))
        vm.poweroff(); check(vm.p.returncode == 0, "power off from the shell")
    finally:
        vm.p.kill()


def deb(name, version, files):
    """A Debian package; `files` has a path and the contents of each file."""
    def tar(files):
        b = io.BytesIO()
        with tarfile.open(fileobj=b, mode="w:gz", format=tarfile.GNU_FORMAT) as t:
            for path, data in files:
                i = tarfile.TarInfo("./" + path); i.size = len(data); i.mode = 0o755; t.addfile(i, io.BytesIO(data))
        return b.getvalue()
    control = f"Package: {name}\nVersion: {version}\nArchitecture: arm64\nMaintainer: Budi <budi@example.org>\nDepends: azzros (>= 0.1.0)\nDescription: A test\n"
    out = b"!<arch>\n"
    for n, d in (("debian-binary", b"2.0\n"), ("control.tar.gz", tar([("control", control.encode())])), ("data.tar.gz", tar(files))):
        out += f"{n:<16}{0:<12}{0:<6}{0:<6}{100644:<8}{len(d):<10}`\n".encode() + d + b"\n" * (len(d) % 2)
    return out


def serve(files):
    """Offer these to the machines over HTTP; returns the port."""
    s = socket.create_server(("127.0.0.1", 0))
    def one(c):
        with c:
            q = b""
            while b"\r\n\r\n" not in q:
                q += c.recv(4096) or b"\r\n\r\n"
            path = q.split(b" ")[1].decode().strip("/")
            c.sendall(b"HTTP/1.1 200 OK\r\nContent-Length: %d\r\nConnection: close\r\n\r\n" % len(files[path]) + files[path])
    def run():
        while True:
            threading.Thread(target=one, args=(s.accept()[0],), daemon=True).start()
    threading.Thread(target=run, daemon=True).start()
    return s.getsockname()[1]


def packages(dir):
    """Programs from packages: who may install them, and who can use them."""
    with open(f"{ROOT}/target/cross/aarch64-unknown-linux-musl/release/amros", "rb") as f:
        program = f.read()  # over 4 MB, so it stays on the disk; it does what the name it is started by says
    entry = b"[Desktop Entry]\nType=Application\nName=Contoh\nExec=/usr/bin/contoh\n"
    port = serve({"besar.deb": deb("besar", "1", [("usr/lib/besar/echo", program)]), "contoh.deb": deb("contoh", "1", [("usr/bin/contoh", b"halo"), ("usr/share/applications/contoh.desktop", entry)])})
    vm = VM(dir)
    try:
        vm.console("sigeros", "Budi Santoso", "rahasia"); vm.login("budi", "rahasia", root=True)
        vm.wait(r"net: \w+ has 10\.0\.2\.15"); vm.sh("echo kopi-susu | useradd -P -c Sari sari")
        c, o = vm.sh(f"cd /home/budi/Unduhan; wget http://10.0.2.2:{port}/contoh.deb -O contoh.deb; wget http://10.0.2.2:{port}/besar.deb -O /tmp/besar.deb; chmod 644 /tmp/besar.deb; cd /")
        c, o = vm.sh("ls -l /tmp/besar.deb && ls -l /home/budi/Unduhan/contoh.deb"); check(c == 0, "two packages are downloaded", "" if c == 0 else o)
        c, o = vm.sh("su sari -c 'dpkg -i /tmp/besar.deb; echo kopi-susu | sudo -S dpkg -i /tmp/besar.deb; dpkg -l'")
        check(o.count("only administrators") == 2 and "besar  " not in o, "an ordinary user cannot install", o.strip().replace("\n", " | "))
        c, o = vm.sh("su budi -c 'dpkg -i /tmp/besar.deb; dpkg -i --force-bad-verify /tmp/besar.deb; dpkg -l'"); check("App Store" in o and "needs sudo" in o and "besar  " not in o, "nor an administrator, if the App Store does not know the package", o.strip().replace("\n", " | "))
        c, o = vm.sh("su budi -c 'echo salah1234 | sudo -S dpkg -i --force-bad-verify /tmp/besar.deb; echo rahasia | sudo -S dpkg -i --force-bad-verify /tmp/besar.deb'"); check("wrong password" in o and "besar 1 installed" in o, "except with sudo and the password, to try it out")
        def usable(when):
            c, o = vm.sh("ls -l /usr/lib/besar; su sari -c '/usr/lib/besar/echo jalan; ls /data/packages; echo x > /run/packages/besar.d/0; rm /run/packages/besar.d/0; echo x > /usr/lib/besar/echo'; echo x > /run/packages/besar.d/0")
            check("-> /run/packages/besar.d/0" in o and "\njalan" in o, f"everybody can start a large program {when}", "" if "\njalan" in o else o)
            check(o.count("denied") + o.count("Read-only") + o.count("read-only") == 5, f"nobody can change or list it {when}", "" if "denied" in o else o)
        usable("at once")

        at = len(vm.log); vm.sh("kill " + vm.desktop())
        vm.wait(r"desktop: 1280x800 ready", 15, at); time.sleep(1); vm.type("rahasia\n"); time.sleep(2)
        vm.key("meta_l", "spc"); time.sleep(0.4); vm.type("contoh"); time.sleep(0.5); vm.key("ret"); time.sleep(1)
        vm.key("ret"); time.sleep(3); vm.shot("deb-1-refused"); check("contoh" not in vm.sh("dpkg -l")[1], "the window installs only what the App Store knows")
        c, o = vm.sh("dpkg -i --force-bad-verify /home/budi/Unduhan/contoh.deb; store source http://10.0.2.2:9; su sari -c 'store source'"); check("contoh 1 installed" in o and "10.0.2.2:9" in o, "everybody can see which server was chosen", o.strip().replace("\n", " | "))

        at = len(vm.log); vm.ser.sendall(b"reboot\r"); vm.wait(r"SigerOS on", 40, at); vm.login("budi", "rahasia", root=True)
        check(all(n in vm.sh("dpkg -l; ls /usr/share/applications")[1] for n in ("besar", "contoh.desktop")), "programs are there after a restart"); usable("after a restart")
        c, o = vm.sh("su sari -c 'store source'"); check("10.0.2.2:9" in o, "the chosen server too", o.strip())
        vm.logged("the log says who installed what", "sari  not an administrator, refused: sudo", "budi  wrong password for sudo", "budi  sudo dpkg as root", "budi  program besar 1 installed, not checked by the App Store", "budi  App Store server: http://10.0.2.2:9")
        c, o = vm.sh("dpkg -r besar contoh; dpkg -l; ls /data/packages /run/packages /usr/lib"); check("besar removed" in o and "besar.d" not in o and "contoh.deb" not in o, "removed without a trace", o.strip().replace("\n", " | "))
        vm.poweroff(); check(vm.p.returncode == 0, "power off")
    finally:
        vm.p.kill()


def memory(dir):
    """Programs until memory is full: the next one is refused, and when it does run out one program ends, not the desktop."""
    hog = f"{dir}/hog"
    # A Homebrew rustc does not have the targets that rustup installs.
    subprocess.run(["rustup", "run", "stable", "rustc", "-O", "--target", "aarch64-unknown-linux-musl", "-C", "linker=rust-lld", "-o", hog, f"{ROOT}/tests/hog.rs"], check=True)
    with open(hog, "rb") as f:
        program = f.read()
    entry = b"[Desktop Entry]\nType=Application\nName=Rakus\nExec=/usr/bin/rakus\n"
    port = serve({"rakus.deb": deb("rakus", "1", [("usr/bin/rakus", program), ("usr/share/applications/rakus.desktop", entry)]), "five": bytes(5 << 20)})
    vm = VM(dir)
    try:
        vm.console("sigeros", "Budi Santoso", "rahasia"); vm.login("budi", "rahasia", root=True)
        vm.wait(r"net: \w+ has 10\.0\.2\.15")
        c, o = vm.sh(f"wget http://10.0.2.2:{port}/rakus.deb -O /tmp/rakus.deb; dpkg -i --force-bad-verify /tmp/rakus.deb"); check("rakus 1 installed" in o, "a program that takes 16 MB is installed", o.strip()[-200:])
        at = len(vm.log); vm.sh("kill " + vm.desktop())
        vm.wait(r"desktop: 1280x800 ready", 15, at); time.sleep(1); vm.type("rahasia\n"); time.sleep(2)
        desktop = vm.desktop()
        def running():
            return len(re.findall(r"(?m)^ *\d+ +[\d.]+ MB +/usr/bin/rakus", vm.sh("ps | grep /usr/bin/rakus")[1]))
        def left():
            return int(re.search(r"MemAvailable:\s+(\d+)", vm.sh("cat /proc/meminfo")[1])[1]) >> 10
        n = 0
        for _ in range(40):
            vm.key("meta_l", "spc"); time.sleep(0.4); vm.type("rakus"); time.sleep(0.5); vm.key("ret"); time.sleep(1)
            if running() == n:
                break
            n += 1
        vm.shot("memory-1-refused"); check(n >= 10 and running() == n and left() < 64, "no further program opens when memory is almost full", f"{n} are open, {left()} MB left")
        pid = re.search(r"(?m)^ *(\d+) +[\d.]+ MB +/usr/bin/rakus", vm.sh("ps | grep /usr/bin/rakus")[1])[1]
        c, o = vm.sh(f"cat /proc/{pid}/oom_score_adj /proc/{desktop}/oom_score_adj"); check(o.split() == ["500", "0"], "programs are marked to go before the desktop", o.strip().replace("\n", " | "))
        for i in range(30):
            vm.sh(f"wget http://10.0.2.2:{port}/five -O /{'run' if i % 2 else 'tmp'}/five-{i}")
            if running() < n:
                break
        time.sleep(1); vm.shot("memory-2-one-less"); now = running(); check(n - 2 <= now < n, "when it runs out a program ends", f"{now} of {n} are left")
        check(vm.desktop() == desktop, "and the desktop stays")
        vm.sh("rm /tmp/five-* /run/five-*"); vm.key("meta_l", "spc"); time.sleep(0.4); vm.type("rakus"); time.sleep(0.5); vm.key("ret"); time.sleep(1)
        check(running() == now + 1, "a program opens again when there is room", f"{running()} are open, {left()} MB left")
        vm.poweroff(); check(vm.p.returncode == 0, "power off")
    finally:
        vm.p.kill()


def kernel_updates(dir):
    """An administrator who is not root replaces the kernel; the new one is kept only if it works."""
    vm = VM(dir)
    try:
        vm.console("sigeros", "Budi Santoso", "rahasia"); vm.login("budi", "rahasia", root=True)
        vm.wait(r"net: \w+ has 10\.0\.2\.15")
        c, o = vm.sh("su budi -c 'kernel check edge'", 60); check(c == 0 and re.search(r"available: +kernel 7\.", o) and "update install --edge" in o, "a newer kernel is found", o.strip().split("\n")[-1])
        t = time.time(); c, o = vm.sh("su budi -c 'id -u; kernel update edge'", 300); check(c == 0 and "1000" in o and "is installed" in o, "an administrator can install it", f"{time.time() - t:.0f}s")
        check("after restart:  kernel 7." in vm.sh("kernel")[1], "it waits for a restart")
        vm.sh("cp /data/boot/state /data/boot/fresh; echo simpan > /home/budi/tetap.txt")
        vm.poweroff()
    finally:
        vm.p.kill()
    # From here on two copies of this computer: one on which the new kernel works, and one on which things go wrong.
    os.mkdir(f"{dir}/b"); shutil.copy(f"{dir}/disk.img", f"{dir}/b/disk.img")
    together((new_kernel, dir), (bad_kernel, f"{dir}/b"))


def restart(vm):
    at = len(vm.log); vm.ser.sendall(b"reboot\r"); vm.wait(r"SigerOS on", 40, at); vm.login("budi", "rahasia", root=True)
    return at


NEW = r"7\.\d+\.\d+-edge-arm64"
OLD = r"6\.\d+\.\d+-current-arm64"


def new_kernel(dir):
    vm = VM(dir); at = 0
    try:
        vm.login("budi", "rahasia", root=True); got = vm.sh("uname -r")[1]
        check(bool(re.search(NEW, got)), "the new kernel runs", got.strip().split("\n")[-1])
        vm.wait(r"desktop: 1280x800 ready", 20, at); vm.wait(r"net: \w+ has 10\.0\.2\.15", 20, at)
        check("simpan" in vm.sh("cat /home/budi/tetap.txt")[1], "screen, network, accounts and files work with it")
        check(not re.search(r"\nmodule \w+: ", vm.log[at:]) and "virtio_gpu" in vm.sh("lsmod")[1] and vm.sh("dmesg | grep disagrees")[0] == 1, "its own drivers are loaded")
        vm.shot("kernel-new")
        vm.wait(r"the new version works", 30, at); check("good" in vm.sh("cat /data/boot/state")[1], "it is confirmed after a while")
        restart(vm); check(bool(re.search(NEW, vm.sh("uname -r")[1])), "it is used again at the next start")
        c, o = vm.sh("su budi -c 'update rollback'"); check(c == 0 and "built-in version" in o, "an administrator can go back by hand", o.strip().split("\n")[-1])
        restart(vm); check(bool(re.search(OLD, vm.sh("uname -r")[1])), "and the built-in kernel runs after that")
        vm.poweroff(); check(vm.p.returncode == 0, "power off")
    finally:
        vm.p.kill()


def bad_kernel(dir):
    vm = VM(dir)
    try:
        # A new kernel that never gets as far as a working desktop: cut the power before it is confirmed.
        vm.wait(r"init: ready", 40)
        vm.p.kill(); vm.p.wait(); vm = VM(dir); vm.login("budi", "rahasia", root=True); got = vm.sh("uname -r")[1]
        check(bool(re.search(OLD, got)), "a kernel that failed is replaced by the built-in one", got.strip().split("\n")[-1]); check("failed, unused: kernel 7." in vm.sh("kernel")[1], "and reported")
        restart(vm); check(bool(re.search(OLD, vm.sh("uname -r")[1])), "and not tried again")
        # Damage on the disk must not stop the computer from starting either.
        vm.sh("cp /data/boot/fresh /data/boot/state; echo x >> /data/boot/drivers-7*; echo x > /data/boot/kernel-7*; sync")
        restart(vm); check(bool(re.search(OLD, vm.sh("uname -r")[1])), "a damaged kernel file is passed over")
        vm.sh("echo nonsense > /data/boot/state; sync"); restart(vm); check(bool(re.search(OLD, vm.sh("uname -r")[1])), "a damaged state file is passed over")
        c, o = vm.sh("kernel rollback"); check(c != 0 and "only one" in o, "with nothing installed, going back says so")
        vm.poweroff(); check(vm.p.returncode == 0, "power off")
    finally:
        vm.p.kill()


def together(*jobs):
    """Run each of the functions with its directory, all at the same time."""
    def one(f, dir):
        global failed
        try:
            f(dir)
        except Exception:
            failed = True
            print(f"FAIL  {f.__name__}\n{traceback.format_exc()}")
    threads = [threading.Thread(target=one, args=j) for j in jobs]
    for t in threads:
        t.start()
    for t in threads:
        t.join()


def scenario(f):
    """Give a function a new computer with an empty disk."""
    def run(_):
        with tempfile.TemporaryDirectory(prefix="amr-vm-") as dir:
            shutil.copy(f"{ROOT}/build/sigeros-test.img", f"{dir}/disk.img")
            os.truncate(f"{dir}/disk.img", 1 << 30)
            f(dir)
    run.__name__ = f.__name__
    return run, None


SCENARIOS = {"fresh": fresh, "session": session, "sharing": sharing, "upgrade": upgrade, "packages": packages, "memory": memory, "clock": left_alone, "off": screen_off, "kernel": kernel_updates}
if __name__ == "__main__":
    together(*(scenario(SCENARIOS[n]) for n in sys.argv[2:] or ("fresh", "session", "sharing", "upgrade", "packages", "memory", "clock", "off")))
    print("pictures in", OUT)
    sys.exit(failed)
