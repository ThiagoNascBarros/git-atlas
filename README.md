<p align="center">
  <img src="docs/imagens/icone.png" alt="GitAtlas icon: a black cat hugging a blue globe" width="128">
</p>

<h1 align="center">GitAtlas</h1>

<p align="center">
  <strong>The free and open-source Git client for Linux</strong><br>
  GitKraken's workflows, with no account and no paid tier. Written in Rust, with GPUI.
</p>

<p align="center">
  <a href="CONSTITUTION.md">Constitution (Portuguese)</a> ·
  <a href="#versions">Versions</a> ·
  <a href="#build-from-source">Build</a> ·
  <a href="README.pt-BR.md">Leia em português</a>
</p>

---

> **GitAtlas is just starting** and is not ready for daily use. Today it shows the history and makes commits, with
> staging by line, stash and undo. Branches and remotes come next.

GitAtlas will show a repository's history as a graph, stage line by line, resolve conflicts, rebase
and work with pull requests, with undo for everything local. It uses the Git installed on your
system, with your configuration and your hooks.

It is a sibling of [Olaria](https://github.com/ThiagoNascBarros/olaria), the C# and .NET IDE for
Linux, and shares its stack, code layout and process.

## Versions

| Version | What it delivers | Status |
|---|---|---|
| 0.1 Foundation | Window, opening repositories, tabs, `.deb` | [Released](https://github.com/ThiagoNascBarros/git-atlas/releases/tag/v0.1.0) |
| 0.2 History | Graph, details, diffs, search | [Released](https://github.com/ThiagoNascBarros/git-atlas/releases/tag/v0.2.0) |
| 0.3 Changes | Staging, commits, stash, undo | [Released](https://github.com/ThiagoNascBarros/git-atlas/releases/tag/v0.3.0) |
| 0.4 Branches | Create, merge, drag and drop, tags, Git Flow | Planned |
| 0.5 Remotes | Clone, fetch, pull, push | Planned |
| 0.6 Conflicts and rebase | Three-way editor, interactive rebase | Planned |
| 0.7 Investigation | Blame, file history, worktrees | Planned |
| 0.8 Integrations | GitHub, pull requests, GitLab | Planned |
| 0.9 Environment | Options, shortcuts, accessibility, English interface | Planned |
| 0.10 Quality | Performance, Flatpak, crash reports | Planned |
| 1.0 | Launch | Planned |

Until 0.9, the app's interface is in Portuguese.

## Build from source

You need a Wayland session with a Vulkan driver, Git 2.20 or newer, [Rust](https://rustup.rs) and,
on Ubuntu:

```bash
sudo apt install build-essential pkg-config libwayland-dev libxkbcommon-dev libfontconfig-dev
```

```bash
cargo run --release
```

The first build takes a while because it includes the UI framework. `rustup` downloads the Rust
version the project uses by itself.

## Development

| Folder | Contents |
|---|---|
| `crates/gitatlas-core` | Backend: everything the app knows about Git. Knows nothing about the UI |
| `crates/gitatlas/src/views` | Screens: show the data they receive and emit events |
| `crates/gitatlas/src/workspace` | Wiring: carries screen events to the backend |

```bash
cargo test --workspace
```

The tests in `crates/gitatlas/tests` open the whole window without needing a screen. To save a
screenshot of each step:

```bash
GITATLAS_SHOTS=/tmp/gitatlas cargo test -p gitatlas --test ui
```

The project's rules are in the [constitution](CONSTITUTION.md). Branches, releases and how to send a
change are in [CONTRIBUTING.md](CONTRIBUTING.md).

## Origin

GitAtlas is an independent implementation, based on public documentation and observable behavior. It
contains no GitKraken code or visual assets and is not affiliated with GitKraken. GitKraken is a
trademark of its owners.

The interface uses [GPUI Kit](https://github.com/longbridge/gpui-kit) (Apache-2.0), the
[Fluent](https://github.com/microsoft/fluentui-system-icons) icons (MIT), the logos of
[Simple Icons](https://github.com/simple-icons/simple-icons) (CC0) and the Inter and Cascadia Code
fonts (OFL). Their licenses sit next to the files in `crates/gitatlas/assets`. The GitHub, GitLab and
Bitbucket logos are trademarks of their owners and only name each service.

## License

GitAtlas is licensed under either of [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your
option. Unless you say otherwise, any contribution you submit is licensed the same way, with no
additional terms. To report a security problem, see [SECURITY.md](SECURITY.md).
