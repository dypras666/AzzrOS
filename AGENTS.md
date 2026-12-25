# AzzrOS: rules for coding agents

- AzzrOS was called amrbianos; this directory still has the old name. Use "AzzrOS" (or `azzros` in file names) in everything new.
- Write README files, docs, code structure, file and identifier names, comments, commit messages and logs in English.
- On-screen text goes through `tr()` in `crates/desktop/src/lang.rs`: the key is the Indonesian text, and every entry has all its translations.
- Several agents work on this repository at once. Work in your own git worktree and branch, not in the main checkout.
- The APK runner is a separate repository, `../azzroid`. AzzrOS only starts its binary and shows its picture.
- The data partition of existing installs is named `amr-data`. Never stop recognising that name: people's files are on it.
- Every GitHub release is named after a letter of the Lampung script, in its traditional order, one letter per release: Ka, Ga, Nga, Pa, Ba, Ma, Ta, Da, Na, Ca, Ja, Nya, Ya, A, La, Ra, Sa, Wa, Ha, Gha. The tag stays numeric (`v0.1.0`) and the title is `AzzrOS 0.1.0 "Ka"`. The script is not in Unicode yet, so write the name in Latin letters and show the letter itself as an image in the release notes.
- Do not create or push a version tag, and do not create a GitHub release (drafts included), until the user explicitly orders that release.
