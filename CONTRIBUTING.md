# Contributing to Needle

Issues and pull requests are welcome.

## Issues

Open an issue for a bug or an idea. For a bug, say which system and which
version of Needle you use (Settings › About), what you did, what you expected,
and what happened. In Settings › Your data, **Copy error report** copies a log
without file paths or your name.

## Pull requests

1. Fork the repository and make a branch.
2. Keep a pull request to one change, and say why it is needed.
3. Follow the style of the code around your change. For settings, follow
   [SETTINGS-STYLE.md](SETTINGS-STYLE.md) if it is in the repository.
4. For Rust, run `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`,
   and `cargo test -p needle-core` before you send it.
5. Do not add your own music, names, accounts, or other personal data to code,
   tests, or pictures. Use made-up data.

The first time you send a pull request, the CLA bot asks you to agree to the
[Contributor License Agreement](CLA.md). You keep your copyright; the agreement
lets NNX include your work in every edition of Needle, including the paid ones.

## Forks

You may keep your own fork and share it for free, for noncommercial purposes.
Give it its own name and icon. Donations are fine. See [LICENSE.md](LICENSE.md).
