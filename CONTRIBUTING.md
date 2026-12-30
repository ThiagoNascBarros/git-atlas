# Contributing to GitAtlas

Thanks for your interest. Bug reports, ideas and pull requests are welcome.

## Before you start

- For a bug, open an issue with your distribution, the GitAtlas version (`gitatlas --version`), the
  Git version (`git --version`) and the steps to reproduce it.
- For a larger change, open an issue first so we can agree on the approach before you write code.
- Security problems go through [SECURITY.md](SECURITY.md), not public issues.

## Setting up

This part is for people who want to change GitAtlas. To only use it, follow "Install" in the [README](README.md#install).

You need a Wayland session with a Vulkan driver, Git 2.20 or newer, [Rust](https://rustup.rs) and, on Ubuntu:

```bash
sudo apt install build-essential pkg-config libwayland-dev libxkbcommon-dev libfontconfig-dev
```

Build and open the app:

```bash
cargo run --release
```

The first build takes a while because it includes the UI framework. `rustup` downloads the Rust version the project uses
by itself.

Before sending a change, run what CI runs:

```bash
cargo fmt --all
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace
```

The tests in `crates/gitatlas/tests` open the whole window without needing a screen. To save a screenshot of each step:

```bash
GITATLAS_SHOTS=/tmp/gitatlas cargo test -p gitatlas --test ui
```

The workspace forbids `unsafe` code, and Clippy denies `unwrap` and `expect` outside tests.

## The rules

The [constitution](CONSTITUTION.md) says what GitAtlas is and what every change respects. Read it
before your first pull request.

## Code layout

- `crates/gitatlas-core` is the backend: everything the app knows about Git. It must not depend on the UI.
- `crates/gitatlas/src/views` only shows data and emits events.
- `crates/gitatlas/src/workspace` connects the views to the backend.

Write code, comments and commit messages in English. The app's interface text is in Portuguese.

## Branches

The project follows git-flow:

- `main`: released versions only, each marked with a tag
- `develop`: integration, and the base for new work
- `feature/Atlas-<number>`: one epic of the board; branches off `develop` and goes back to it
- `release/<version>`: branches off `develop` and goes to `main` and `develop`
- `hotfix/<version>`: branches off `main` and goes to `main` and `develop`

Open pull requests against `develop`. Commit messages follow
[Conventional Commits](https://www.conventionalcommits.org/), such as `feat(core): ...` or
`fix: ...`.

## Releasing

1. In `release/<version>`, update `version` in `Cargo.toml`, the `CHANGELOG.md` and the
   download link, file name and version table in both READMEs
2. Merge into `main` and tag it `v<version>`
3. GitHub Actions builds, tests the installation and publishes the `.deb` to Releases
4. Merge back into `develop`

## License

Unless you say otherwise, any contribution you submit is dual licensed under
[MIT](LICENSE-MIT) and [Apache-2.0](LICENSE-APACHE), like the rest of GitAtlas, with no additional
terms.
