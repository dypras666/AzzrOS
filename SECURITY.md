# Security

SigerOS is alpha software. It has had no independent security review, and the disk is not encrypted. What else is missing is on the [limits](https://github.com/dypras666/SigerOS/wiki/Limits) page.

## Report a problem

Please do not open a public issue for a security problem. Use [Report a vulnerability](https://github.com/dypras666/SigerOS/security/advisories/new) instead: only you and the maintainer can read what you write there. Tell us

- the version or commit, and whether it ran in QEMU or on a board
- what somebody could do with the problem
- the steps that show it

## What gets repaired

Only the newest version. There are no releases yet, so for now that is the `main` branch.

Problems in these parts matter most:

- updates and their signatures: `crates/kpkg`, `crates/mkrepo`, `crates/os/src/update.rs`
- accounts and the tools that run as root: `crates/accounts`, `crates/os/src/session.rs`
- file sharing and remote control: `crates/os/src/smb.rs`, `crates/os/src/vncd.rs`
- the App Store: `crates/os/src/store.rs`

The kernel comes from [Armbian](https://github.com/armbian/build). Please report a problem in the kernel itself there or to the kernel developers, and tell us too if SigerOS needs a newer one.
