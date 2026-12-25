# amrbianos

A small desktop operating system for ARM64 computers. The kernel is Armbian's; everything above it is written in Rust.

| Part | What it is | Where |
|---|---|---|
| Boot program | UEFI, unpacks the kernel, falls back if an updated kernel fails | `crates/loader` |
| System | init, drivers, network, accounts, shell and 57 tools in one static program | `crates/os` |
| Desktop | Compositor, dock, menu bar, search, 9 programs. No X11, Wayland or GTK | `crates/desktop` |
| Accounts | Users, passwords and groups in the usual Linux files | `crates/accounts` |
| Network | SMB listing, RDP and VNC viewers, VNC server | `crates/net` |
| Kernel packages | Signature check, unpacking, choice of drivers | `crates/kpkg` |
| Image builder | GPT, FAT, initrd | `crates/mkimage`, `crates/gptlite` |

`upstream/armbian-build` is a clone of Armbian's build framework, for reference only. The build does not use it.

## Running it

```bash
./build.sh vm    # build/amrbianos-vm.img
./run.sh         # start it in QEMU; ./run.sh --reset starts over with an empty disk
```

Needs `rustup`, and `qemu` for `run.sh`. After a new `./build.sh vm`, `./run.sh` updates the system on the existing disk and leaves your files alone.
The desktop takes on the size of the QEMU window, full screen included.

| Keys | Action |
|---|---|
| ⌘ Space | Search programs and files, or calculate |
| ⌘ Tab | Next window |
| ⌘ N / W / M / Q | New / close / minimise / quit |
| ⌘ C / V / X / Z / S | Copy / paste / cut / undo / save |
| ⌘ L | Lock the screen |

⌘ is the Super/Windows key; Alt works too. Drag a window to the left, right or top edge to tile it.

## First start and accounts

The first start asks for a language, a computer name and time zone, the first account, and a look. A board without a screen asks the same on its serial port.
The first account is an administrator. More are added under Settings > Users, or in the terminal:

```bash
sudo useradd -c "Sari Dewi" sari    # asks for a password; add -G sudo for an administrator
sudo usermod -aG sudo sari          # make an administrator; -rG takes it back
sudo userdel sari                   # keeps the files; -r deletes them too
passwd                              # change your own password
```

- Accounts are in `/etc/passwd`, `/etc/shadow` and `/etc/group`, with SHA-512 passwords. `/etc` is in memory; the lasting copy is `/data/etc`.
- The desktop runs as whoever logged in, not as root. Administrators use `sudo`, and may update the kernel without a password because kernels are signed.
- People cannot read each other's files. FAT32 has no owners, so each home in `/data/home` is mounted with its user as the owner of everything in it.
- The disk is not encrypted: whoever takes it out can read it.
- On an installation from before there were accounts, the existing files go to the first account.
- A forgotten password can only be replaced by another administrator, with `sudo passwd NAME`.

## Other computers

The Network program opens folders and screens of other computers, and shares this one's.

| From | To | How |
|---|---|---|
| AzzrOS | Windows, Mac or NAS folders | SMB 3. They appear in Files, and under `/net/USER/COMPUTER/FOLDER` |
| AzzrOS | Windows desktop | RDP, with Remote Desktop switched on in Windows |
| AzzrOS | Mac screen, or any VNC server | VNC, with Screen Sharing and its VNC password switched on |
| Windows, Mac | The folder `Publik` in your home | `\\ADDRESS\Publik` or `smb://ADDRESS/Publik`, with your user name and the password the program shows |
| Mac, or a VNC program elsewhere | This screen | `vnc://ADDRESS`, with the password the program shows. Windows has no VNC viewer of its own |

```bash
smb list 192.168.1.10 -u budi                 # the password is read from standard input
smb mount //192.168.1.10/Dokumen -u budi      # opens it, and prints where
smb umount /net/budi/192.168.1.10/Dokumen
```

- Nothing is shared until you switch it on, and only while you are logged in. The passwords are random and are not the one of your account.
- **VNC is not encrypted, and its passwords have at most 8 letters.** Use it on a network you trust. RDP is encrypted. SMB never sends the password itself, but the files may travel in the clear.
- The first time you connect to a Windows desktop its certificate is remembered. If it changes later you are asked before going on.
- Not there yet: finding computers by itself, a shared clipboard, sound, and copying files over a remote screen.
- Tried between two AzzrOS machines, and against impacket (SMB client and server), macOS's own SMB client, QEMU's VNC server and an IronRDP server. **Not yet tried against a real Windows computer or a Mac's Screen Sharing.**
- In QEMU, `run.sh` makes the shared folder and screen reachable from the host as `smb://127.0.0.1:4450/Publik` and `vnc://127.0.0.1:5901`.

## Languages

Indonesian (the default), English, Malay, Spanish, French and German, under Settings > Language. The command-line tools speak English only.
Translations live in `crates/desktop/src/lang.rs`. The tests fail when a text is missing, has a letter the fonts lack, or does not fit its button.
The fonts hold Latin letters only, so Arabic, Chinese and the like would need another font first.

## Kernel updates

In Settings > Kernel, or in the terminal:

```bash
kernel                  # what is running, built in, or waiting for a restart
kernel check edge       # look for a newer one; branches: current, edge
kernel update edge      # download and install; used after a restart
kernel rollback         # return to the built-in kernel
```

- Packages come from Armbian over plain HTTP. The index has to be signed with Armbian's key, which is built in, and the package has to match the index.
- The built-in kernel is never overwritten. Updates go to `/data/boot` on the data partition and take about 40 MB (150 MB while installing).
- A new kernel is on trial until the desktop (or a serial shell) has been up for 12 seconds. If it does not get there, the next start uses the previous kernel. A kernel that panics restarts by itself after 10 seconds; one that hangs needs the power switched off and on.
- Only the kernel and its drivers are updated this way, not the desktop or tools.

`./build.sh kernel [current|edge]` moves the kernel used for new images, recorded in `kernel.lock`.

## ARM boards

`./build.sh sbc` adds Rockchip, Allwinner and Amlogic drivers. **This image has never been tried on a real board.**
The board must already have firmware with UEFI support, such as U-Boot in SPI flash. The image contains no U-Boot; its first 16 MB are left
empty (apart from the partition table) for board firmware kept on the SD card.

The first start stretches the data partition to the end of the disk and formats it. This only happens while the `amr-data` partition is still blank.

## Limits

- Ordinary Linux programs (Firefox, LibreOffice, `apt` packages) do not run: there is no glibc, X11, Wayland or package manager.
- No Wi-Fi, sound, Bluetooth, GPU acceleration or HTTPS yet. Network is wired, IPv4 only.
- One person at a time: logging out closes that person's programs. The shared screen is the same one that is in front of the computer.
- US keyboard layout only. The shell has no `if`, `for` or `$(...)` yet.
- Files are kept on FAT32: at most 4 GB each. They have no permissions of their own: everything in a home belongs to its user.

## Tests

```bash
cargo test --release            # SHOTS=dir keeps pictures of the desktop
cargo test -p desktop           # debug build: also checks that button texts fit
python3 tests/vm.py dir         # boots five machines in QEMU at once; needs a test image, see the top of the file
python3 tests/vm.py dir kernel  # kernel update, fallback and rollback; downloads about 90 MB
```

## Licence

The kernel is GPL-2.0; if you pass an image on, pass on its source too. The Inter and JetBrains Mono fonts are under the OFL (`assets/`).
Icons, logo and wallpapers were made for this project. It contains no Apple assets and no Armbian logo.
