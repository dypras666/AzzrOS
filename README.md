<p align="center"><img src="assets/brand/sigeros-mark.svg" width="180" alt="A golden siger, the crown of Lampung, with nine points"></p>

<h1 align="center">SigerOS</h1>

<p align="center">A small desktop operating system for ARM64 computers, written in Rust on the Armbian kernel.<br>
Named after the siger, the golden crown of Lampung in Indonesia.</p>

<p align="center"><a href="#install">Install</a> · <a href="https://github.com/dypras666/SigerOS/wiki">Wiki</a> · <a href="LICENSE">MIT licence</a></p>

<p align="center">
<a href="https://www.bestpractices.dev/projects/18709/baseline-1"><img src="https://www.bestpractices.dev/projects/18709/baseline" alt="OpenSSF Baseline status"></a>
<a href="https://api.reuse.software/info/github.com/dypras666/SigerOS"><img src="https://api.reuse.software/badge/github.com/dypras666/SigerOS" alt="REUSE status"></a>
</p>

> [!WARNING]
> **SigerOS is alpha software and is not ready for production.** Do not use it for daily work, on a server, or with files you have no copy of.
>
> - It has only run in QEMU virtual machines, never on a real ARM board.
> - It has had no independent security review, and the disk is not encrypted.
> - There are no releases yet. Anything can still change, including how files and settings are stored.

![The SigerOS desktop with the terminal, the file manager and the calculator open](docs/screenshots/desktop.png)

| | |
|---|---|
| ![The start-up picture: a golden siger above the name SigerOS](docs/screenshots/boot.png) **Start-up.** The siger lights up from the middle as the system loads. | ![The first step of the setup, with a greeting in Lampung and a choice of languages](docs/screenshots/setup.png) **Setup.** It greets you in Lampung, then takes four steps: language, computer, account, look. |
| ![Searching for a file by name](docs/screenshots/search.png) **Search.** ⌘ Space finds programs and files, and calculates. | ![The Updates page in Settings](docs/screenshots/updates.png) **Updates.** Interrupted downloads continue, and a bad update is undone. |

## Install

For now, installing SigerOS means building it and starting it in a virtual machine. You need [rustup](https://rustup.rs) and [QEMU](https://www.qemu.org/download/) (`brew install qemu` on a Mac).

```bash
git clone https://github.com/dypras666/SigerOS.git
cd SigerOS
./build.sh vm    # downloads the kernel and makes build/sigeros-vm.img
./run.sh         # starts it in a window
```

Then follow the four steps on the screen. The account you make there is the administrator.

- Drag the window larger, and the desktop takes on its size.
- To update later: shut SigerOS down, then `git pull && ./build.sh vm && ./run.sh`. Your files stay.
- To start over: `./run.sh --reset`. This erases everything in the virtual machine.

It is developed on a Mac with Apple silicon. On a computer without an ARM processor it has to be emulated, which is much slower.

## Documentation

Everything else is in the [wiki](https://github.com/dypras666/SigerOS/wiki):

- **Using it:** [desktop and shortcuts](https://github.com/dypras666/SigerOS/wiki/Desktop), [accounts](https://github.com/dypras666/SigerOS/wiki/Accounts), [other computers](https://github.com/dypras666/SigerOS/wiki/Other-Computers), [programs and the App Store](https://github.com/dypras666/SigerOS/wiki/Programs), [updates](https://github.com/dypras666/SigerOS/wiki/Updates), [limits](https://github.com/dypras666/SigerOS/wiki/Limits)
- **Working on it:** [contributing](CONTRIBUTING.md), [how it is built](https://github.com/dypras666/SigerOS/wiki/Architecture), [tests](https://github.com/dypras666/SigerOS/wiki/Testing), [publishing an update](https://github.com/dypras666/SigerOS/wiki/Publishing-Updates), [ARM boards](https://github.com/dypras666/SigerOS/wiki/ARM-Boards), [name and logo](https://github.com/dypras666/SigerOS/wiki/Name-and-Logo)

## Licence

SigerOS is under the [MIT licence](LICENSE). What comes from others keeps its own licence. The Rust libraries it is built with are under permissive ones, except `ucs2` in the boot program (MPL-2.0).
The kernel is GPL-2.0; if you pass an image on, pass on its source too. The Inter, JetBrains Mono and Azzura Lampung fonts are under the OFL (`crates/kit/assets/`).
Icons, logo and wallpapers were made for this project. It contains no Apple assets and no Armbian logo.
