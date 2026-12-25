# Contributing

Bug reports, ideas and code are welcome, in English or Indonesian.

## Report a bug or suggest something

Open an [issue](https://github.com/dypras666/SigerOS/issues). For a bug, say which version or commit you ran, whether it was in QEMU or on a board, and which steps show it. For a security problem, follow [SECURITY.md](SECURITY.md) instead.

## Change the code

1. Fork the repository and make a branch.
2. Make the change, and run `cargo test --workspace --locked` and `cargo clippy --workspace --locked`.
3. Open a pull request that says what changes and why. GitHub runs the unit tests and builds the image.

What a change needs:

- **Tests.** New functionality comes with automated tests. A repaired bug comes with a test that fails without the repair. How to run all of them is in the [wiki](https://github.com/dypras666/SigerOS/wiki/Testing).
- **No new warnings** from the compiler or from Clippy.
- **Copyright and licence** in the first lines of a new file, as in the files next to it. Files that cannot hold a comment are listed in `REUSE.toml`. `uvx --from 'reuse[charset-normalizer]' reuse lint` checks it.
- **English** in code, comments, file names, docs and commit messages. Text on the screen goes through `tr()` in `crates/desktop/src/lang.rs`, with all its translations.

How the parts fit together is described in [Architecture](https://github.com/dypras666/SigerOS/wiki/Architecture). By contributing you agree that your work is under the [MIT licence](LICENSE).
