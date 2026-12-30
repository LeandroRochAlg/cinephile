# Contributing to Cinephile

Cinephile is a Windows catalog for local film and TV collections. Bug reports, accessibility fixes, documentation, and improvements to the English and Brazilian Portuguese interface are welcome.

## Build and run on Windows

1. Install [stable Rust](https://rustup.rs/) with the Windows MSVC toolchain and the **Desktop development with C++** workload from [Visual Studio Build Tools](https://visualstudio.microsoft.com/downloads/). Install the check tools with `rustup component add rustfmt clippy` if they are missing.
2. Fork the repository, clone your fork, and create a branch from `main`.
3. Run `cargo run --locked`. To scan media, install FFmpeg or set the `ffprobe.exe` path in Settings. See the [Windows setup instructions](README.md#windows-setup). Use a sample folder to reproduce issues that depend on a particular file layout.

Set `CINEPHILE_HOME` to a separate directory and `CINEPHILE_PORT` to an available loopback port when testing alongside an installed copy.

## Open a pull request

- Run `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`, and `cargo test --locked`.
- Verify changes in the local app. For interface changes, check English and Brazilian Portuguese, keyboard navigation, and the narrow layout.
- Update the README and relevant documentation for any changes to user-facing behavior, configuration, or release setup. Refresh screenshots that no longer match the documented flow.
- Use two spaces for indentation. Keep commits focused and write English commit subjects in the form `type: action to achieve an outcome`.
- Open a pull request from your fork to `main`. Describe what changed, how you verified it, and link the relevant issue. Include a screenshot for visible changes when it helps a reviewer.

## Report a bug

Search [existing issues](https://github.com/LeandroRochAlg/cinephile/issues) first. Include the Cinephile version, Windows version, steps to reproduce the problem, and what you expected to happen. Remove credentials, personal paths, and private library data from reports. See the [security policy](SECURITY.md) to report a vulnerability privately.

Browse [good first issues](https://github.com/LeandroRochAlg/cinephile/labels/good%20first%20issue) for a place to start.
