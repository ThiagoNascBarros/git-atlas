<p align="center">
  <img src="docs/imagens/icone.png" alt="GitAtlas icon: a black cat hugging a blue globe" width="128">
</p>

<h1 align="center">GitAtlas</h1>

<p align="center">
  <strong>The free and open-source Git client for Linux</strong><br>
  GitKraken's workflows, with no account and no paid tier. Written in Rust, with GPUI.
</p>

<p align="center">
  <a href="#install">Install</a> ·
  <a href="#versions">Versions</a> ·
  <a href="CONTRIBUTING.md">Contribute</a> ·
  <a href="README.pt-BR.md">Leia em português</a>
</p>

---

> **GitAtlas is just starting** and is not ready for daily use. Today it shows the history, makes commits with
> staging by line, stash and undo, works with branches, merges, tags and Git Flow, clones, fetches, pulls and
> pushes, solves conflicts, rebases and edits old commits, and shows who wrote each line of a file. GitHub and pull
> requests come next.

GitAtlas will show a repository's history as a graph, stage line by line, resolve conflicts, rebase
and work with pull requests, with undo for everything local. It uses the Git installed on your
system, with your configuration and your hooks.

It is a sibling of [Olaria](https://github.com/ThiagoNascBarros/olaria), the C# and .NET IDE for
Linux, and shares its stack, code layout and process.

## Install

This is all you need to use GitAtlas. There is nothing to compile and no account to create.

It runs on **Ubuntu 24.04 or newer**, on 64-bit Intel or AMD computers.

1. [**Download GitAtlas 0.7.0**](https://github.com/ThiagoNascBarros/git-atlas/releases/download/v0.7.0/gitatlas_0.7.0_amd64.deb) (20 MB). The file goes to your
   Downloads folder.
2. Open the terminal with <kbd>Ctrl</kbd> <kbd>Alt</kbd> <kbd>T</kbd>, paste this line and press <kbd>Enter</kbd>. It
   asks for your computer's password:

   ```bash
   sudo apt install ~/Downloads/gitatlas_0.7.0_amd64.deb
   ```

3. Open **GitAtlas** from your applications menu and choose a folder that has a Git repository.

**To update**, do the same with the newest file from the [releases page](https://github.com/ThiagoNascBarros/git-atlas/releases). Your settings stay.
**To remove it**, run `sudo apt remove gitatlas`.

<details>
<summary>Something went wrong?</summary>

- **`Unsupported file`**: the file is in another folder. Change `~/Downloads` to where it is.
- **`Depends: libc6`**: your Ubuntu is older than 24.04.
- **It installs but does not open**: GitAtlas needs a Wayland session, which is Ubuntu's default, and a graphics driver
  with Vulkan. On the login screen, click the gear and choose "Ubuntu", not "Ubuntu on Xorg".
- **Anything else**: [open an issue](https://github.com/ThiagoNascBarros/git-atlas/issues/new) and tell us what
  happened.

</details>

## Versions

| Version | What it delivers | Status |
|---|---|---|
| 0.1 Foundation | Window, opening repositories, tabs, `.deb` | [Released](https://github.com/ThiagoNascBarros/git-atlas/releases/tag/v0.1.0) |
| 0.2 History | Graph, details, diffs, search | [Released](https://github.com/ThiagoNascBarros/git-atlas/releases/tag/v0.2.0) |
| 0.3 Changes | Staging, commits, stash, undo | [Released](https://github.com/ThiagoNascBarros/git-atlas/releases/tag/v0.3.0) |
| 0.4 Branches | Create, merge, drag and drop, tags, Git Flow | [Released](https://github.com/ThiagoNascBarros/git-atlas/releases/tag/v0.4.0) |
| 0.5 Remotes | Clone, fetch, pull, push | [Released](https://github.com/ThiagoNascBarros/git-atlas/releases/tag/v0.5.0) |
| 0.6 Conflicts and rebase | Three-way editor, interactive rebase | [Released](https://github.com/ThiagoNascBarros/git-atlas/releases/tag/v0.6.0) |
| 0.7 Investigation | Blame, file history, worktrees | [Released](https://github.com/ThiagoNascBarros/git-atlas/releases/tag/v0.7.0) |
| 0.8 Integrations | GitHub, pull requests, GitLab | Planned |
| 0.9 Environment | Options, shortcuts, accessibility, English interface | Planned |
| 0.10 Quality | Performance, Flatpak, crash reports | Planned |
| 1.0 | Launch | Planned |

Until 0.9, the app's interface is in Portuguese.

## Contributing

Want to change GitAtlas or build it yourself? [CONTRIBUTING.md](CONTRIBUTING.md) has the tools, the code layout and how
to send a change. The project's rules are in the [constitution](CONSTITUTION.md), in Portuguese.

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
