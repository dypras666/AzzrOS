# SigerOS: rules for coding agents

- SigerOS was called amrbianos and then AzzrOS; this directory still has the first name. Use "SigerOS" (or `sigeros` in file names) in everything new.
- Programs in other repositories rely on some names from before. Keep them working: a package may say `Depends: azzros`, the desktop hands a program its window in `AZZROS_WINDOW`, `.desktop` files may have `X-AzzrOS-Size` and `X-AzzrOS-Extensions`, the store's list is in `/var/lib/azzros-store`, and the crate for windows is `azzros-kit`.
- The mark is the siger, the crown of Lampung with nine points, drawn by `crates/brand`. Its points come in four groups, from the middle outwards. Do not leave points out, except in the small version there.
- Write README files, docs, code structure, file and identifier names, comments, commit messages and logs in English.
- Keep the README short: what it is, the alpha notice, pictures and how to install. Everything else belongs in the wiki, https://github.com/dypras666/SigerOS/wiki, a git repository of its own (`SigerOS.wiki.git`).
- On-screen text goes through `tr()` in `crates/desktop/src/lang.rs`: the key is the Indonesian text, and every entry has all its translations.
- Several agents work on this repository at once. Work in your own git worktree and branch, not in the main checkout.
- `main` is protected on GitHub: nobody pushes to it directly, the owner included. Push your branch, open a pull request with `gh pr create`, and merge it only when the tests have passed. Do not turn the protection off to get a push through: the OpenSSF Baseline badge states that it is on.
- The APK runner is a separate repository, `../azzroid`. SigerOS only starts its binary and shows its picture.
- The data partition of existing installs is named `amr-data`. Never stop recognising that name: people's files are on it.
- Every GitHub release is named after a letter of the Lampung script, in its traditional order, one letter per release: Ka, Ga, Nga, Pa, Ba, Ma, Ta, Da, Na, Ca, Ja, Nya, Ya, A, La, Ra, Sa, Wa, Ha, Gha. The tag stays numeric (`v0.1.0`) and the title is `SigerOS 0.1.0 "Ka"`. The script is not in Unicode yet, so write the name in Latin letters and show the letter itself as an image in the release notes.
- Do not create or push a version tag, and do not create a GitHub release (drafts included), until the user explicitly orders that release.
