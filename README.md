<img src="assets/brand/sigeros-mark.svg" width="160" alt="A golden siger with nine points">

# SigerOS

A small desktop operating system for ARM64 computers. The kernel is Armbian's; everything above it is written in Rust.
It is named after the siger, the golden crown of Lampung in Indonesia. Until December 2026 it was called AzzrOS, and amrbianos before that.

> [!WARNING]
> **SigerOS is alpha software and is not ready for production.** Do not use it for daily work, on a server, or with files you have no copy of.
>
> - It has only run in QEMU virtual machines, never on a real ARM board.
> - It has had no independent security review, and the disk is not encrypted.
> - There are no releases yet. Anything can still change, including how files and settings are stored.

| Part | What it is | Where |
|---|---|---|
| Boot program | UEFI, unpacks the kernel, falls back if an update fails | `crates/loader`, `crates/bootstate` |
| System | init, drivers, network, accounts, shell and 60 tools in one static program | `crates/os` |
| Desktop | Compositor, dock, menu bar, search, 10 programs. No X11, Wayland or GTK | `crates/desktop` |
| Program windows | What a program from a package draws with, and how it talks to the desktop | `crates/kit` |
| Program packages | Reading, installing and making `.deb` files | `crates/deb`, `crates/mkdeb` |
| Accounts | Users, passwords and groups in the usual Linux files | `crates/accounts` |
| Logo | The mark, the name and the start-up picture, drawn by the boot program and then by the desktop | `crates/brand` |
| Network | SMB listing, RDP and VNC viewers, VNC server | `crates/net` |
| Updates | Signature check, unpacking, choice of drivers; making the update repository | `crates/kpkg`, `crates/mkrepo` |
| Image builder | GPT, FAT, initrd | `crates/mkimage`, `crates/gptlite` |

`upstream/armbian-build` is a clone of Armbian's build framework, for reference only. The build does not use it.

## Running it

```bash
./build.sh vm    # build/sigeros-vm.img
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
| Right click in Files | Open, copy, cut, paste and more; Ctrl C / X / V work there too |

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
- The desktop runs as whoever logged in, not as root. Administrators use `sudo`, and may install updates without a password because updates are signed.
- People cannot read each other's files. FAT32 has no owners, so each home in `/data/home` is mounted with its user as the owner of everything in it.
- The disk is not encrypted: whoever takes it out can read it.
- On an installation from before there were accounts, the existing files go to the first account.
- A forgotten password can only be replaced by another administrator, with `sudo passwd NAME`.

## Other computers

The Network program opens folders and screens of other computers, and shares this one's.

| From | To | How |
|---|---|---|
| SigerOS | Windows, Mac or NAS folders | SMB 3. They appear in Files, and under `/net/USER/COMPUTER/FOLDER` |
| SigerOS | Windows desktop | RDP, with Remote Desktop switched on in Windows |
| SigerOS | Mac screen, or any VNC server | VNC, with Screen Sharing and its VNC password switched on |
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
- Tried between two SigerOS machines, and against impacket (SMB client and server), macOS's own SMB client, QEMU's VNC server and an IronRDP server. **Not yet tried against a real Windows computer or a Mac's Screen Sharing.**
- In QEMU, `run.sh` makes the shared folder and screen reachable from the host as `smb://127.0.0.1:4450/Publik` and `vnc://127.0.0.1:5901`.

## Automatic lock and screen saver

After 10 minutes without input the screen saver starts and the screen is locked. Settings > Lock Screen changes the time (1 to 60 minutes), the screen saver, and whether to lock.

| Screen saver | What it does | Measured in QEMU |
|---|---|---|
| Clock | The time on black, in another place every minute so that nothing burns in | 2 to 8 ms of processor time and 1 wake-up in 62 s |
| Screen Off | Stops the video signal, so that the monitor goes to sleep. In a virtual machine the screen only turns black | No processor time and no wake-ups in 20 s |
| None | The desktop or the lock screen stays visible | 20 to 75 ms and 49 wake-ups in 20 s |

- Clock and Screen Off use no extra memory. While either is on, the desktop paints nothing else and the programs in it are not asked for updates; they do go on running.
- The key or click that ends it does nothing else.
- Switching a monitor off and on again was tried with QEMU's display driver only, not with a real monitor.

## Languages

Indonesian (the default), English, Malay, Spanish, French and German, under Settings > Language. The command-line tools speak English only.
Translations live in `crates/desktop/src/lang.rs`. The tests fail when a text is missing, has a letter the fonts lack, or does not fit its button.
The fonts hold Latin letters only, so Arabic, Chinese and the like would need another font first.

## Programs and the App Store

Programs are `.deb` packages, and all of them come through the App Store: `dpkg` refuses a package that is not on the store's signed list. The App Store itself is in the dock; the terminal can do the same:

```bash
store                      # what there is
store install PROGRAM      # with whatever it needs; also: update [PROGRAM...], refresh
dpkg -l                    # what is installed; dpkg -r PROGRAM removes one
app-store submit FILE.deb  # send in your own program; for now, all that pass the checks are approved at once
```

Only administrators can install and remove. To try out your own package before submitting it: `sudo dpkg -i --force-bad-verify FILE.deb`, or `./run.sh --install FILE.deb` for the computer in QEMU.

A program is one static executable, a `.desktop` file in `/usr/share/applications` and a PNG icon in `/usr/share/icons/hicolor/256x256/apps`. Its package needs `Depends: sigeros (>= 0.1.0)`; the former name `azzros` is accepted too. `crates/mkdeb` makes the package. Lembar, the spreadsheet, is an example.

The window, the server and how to submit are described in the App Store's own repository, `../azzros-store`. In this one:

- `store/key.asc` is the key the list has to be signed with, and `store/source` the address of the server. **It is still the address of the development computer as QEMU sees it**, and has to change once the server has a place of its own. `sudo store source ADDRESS` changes it on one computer.
- Packages in `build/programs` are built into the image and installed at the first start. Without the App Store's package there (`azzros-store/package.sh` makes it), the image has only the `store` command.
- Installed programs are kept in `/data/packages` and unpacked into memory at each start, so a new system image does not remove them. Files of 4 MB and more stay on the disk; users see them, to read only, under `/run/packages`.
- A program that is too large for that brings its files as an image, `/usr/lib/<package>/<name>.squashfs`, which is mounted read-only on `/usr/lib/<package>/<name>`. The kernel trusts what is in an image, so only packages named in `crates/os/src/images.rs` get this; the browser is the one so far.

### Android apps

Azzroid (Azzura Android Emulator) opens `.apk` files, from the file manager, the search or the terminal, and its icon lists the ones in the user's folders. It is a program like the others, in a repository of its own, `azzroid`, and has to be installed first:

```bash
package/build.sh                                               # in the azzroid repository
./run.sh --install ../azzroid/package/out/azzroid_*_arm64.deb  # here, with the virtual machine switched off
```

It runs apps written in Java or Kotlin with ordinary views, without Android. Apps with native code (Flutter, Unity, React Native) do not run, and apps have no network yet; `azzroid --info APP.apk` says what an app needs. The Azzroid README has the details.

## Updates

SigerOS itself and the Linux kernel are updated in the same place: Settings > Updates, or the terminal.

```bash
update                     # what is running, waiting for a restart, unfinished or failed
update check               # look for newer versions; --edge for the newest kernel branch
update install             # everything there is; or name one: system, kernel
update resume              # go on with an update that was cut short; also: pause, cancel
update rollback            # return to the version before; reset returns to the one in the image
update history
update source [ADDRESS]    # where SigerOS updates come from; - returns to the address in the image
```

Everybody can look; only administrators can change something. `kernel check|update|rollback` still works for the kernel alone.

**Interrupted downloads** go on where they stopped: after a lost connection by themselves, after a power cut or a restart with `update resume` or the button in Settings.

**A bad update should not leave a computer that does not start.**

- The versions in the image are never overwritten. Updates are separate files in `/data/boot`, and become active only once they are complete and checked. A new system has to pass a self-test first, on the computer itself.
- A new version is on trial until the desktop (without a screen: a shell or the network) has been up for 12 seconds. If it panics, or is not up after 90 seconds, the computer restarts with the previous version and says so.
- A computer that hangs without a panic has to be switched off by hand. The next start then uses the previous version.
- If init crashes, it starts over in place instead of taking the kernel down with it. Open programs are lost, files are not.
- With an update installed, "Press a key to choose another version" appears for half a second at the start. The menu offers the installed, the previous and the built-in version.

Both kinds of packages come over plain HTTP. The index has to be signed with the right key (Armbian's for the kernel, yours for SigerOS), and each package has to match the index.
A kernel takes about 40 MB, and 150 MB while installing; the system less than 1 MB.

### Publishing an update

```bash
./release.sh init http://server/path     # once: makes the signing key and remembers the address in update/
./build.sh vm                            # images made from now on look for updates there
# for each release: raise the version in Cargo.toml, then
./release.sh patch "Fixes the clock."    # or security, feature; each further argument is one more line of notes
```

Then copy `build/repo` to that server; any web server that answers plain HTTP will do. The key is `~/.config/sigeros/signing.pem`.
Keep a copy of it and never publish it: installed computers accept updates only from that key.

`./build.sh kernel [current|edge]` moves the kernel used for new images, recorded in `kernel.lock`.

## ARM boards

`./build.sh sbc` adds Rockchip, Allwinner and Amlogic drivers. **This image has never been tried on a real board.**
The board must already have firmware with UEFI support, such as U-Boot in SPI flash. The image contains no U-Boot; its first 16 MB are left
empty (apart from the partition table) for board firmware kept on the SD card.

The first start stretches the data partition to the end of the disk and formats it. This only happens while the `amr-data` partition is still blank.

## Limits

- Ordinary Linux programs (Firefox, LibreOffice, `apt` packages) do not run: there is no glibc, X11 or Wayland. Packages have to be made for SigerOS.
- No Wi-Fi, sound, Bluetooth, GPU acceleration or HTTPS yet. Network is wired, IPv4 only.
- One person at a time: logging out closes that person's programs. The shared screen is the same one that is in front of the computer.
- US keyboard layout only. The shell has no `if`, `for` or `$(...)` yet.
- Files are kept on FAT32: at most 4 GB each. They have no permissions of their own: everything in a home belongs to its user.

## Tests

```bash
cargo test --release            # SHOTS=dir keeps pictures of the desktop
cargo test -p desktop           # debug build: also checks that button texts fit
python3 tests/vm.py dir         # boots eight machines in QEMU at once; needs a test image, see the top of the file
python3 tests/vm.py dir kernel  # kernel update, fallback and rollback; downloads about 90 MB
python3 tests/update.py build/kernel-*    # system updates: broken connection, power cut, kernel panic, dead desktop
```

## Licence

SigerOS is under the MIT licence, see `LICENSE`. What comes from others keeps its own licence. The Rust libraries it is built with are under permissive ones, except `ucs2` in the boot program (MPL-2.0).
The kernel is GPL-2.0; if you pass an image on, pass on its source too. The Inter, JetBrains Mono and Azzura Lampung fonts are under the OFL (`crates/kit/assets/`).
Icons, logo and wallpapers were made for this project. It contains no Apple assets and no Armbian logo.
The mark is a siger with the nine points of the Pepadun people, drawn for this project. `cargo run -p brand --example pictures` writes the files in `assets/brand` again.
