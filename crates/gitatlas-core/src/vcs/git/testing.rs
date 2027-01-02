//! A repository in a temporary folder, for the tests of this crate and of the interface.
#![allow(clippy::unwrap_used, reason = "only the tests use it")]

use std::{
    fs,
    io::Write as _,
    path::Path,
    process::{Command, Stdio},
};

use super::{Git, Repository};

/// Writes a program that the test then runs.
///
/// Another process does the writing. A file this one has open is inherited by what the other
/// tests start at that moment, and the system refuses to run it: "Text file busy".
pub fn program(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut shell = Command::new("sh")
        .args(["-c", r#"rm -f "$1" && cat > "$1" && chmod 700 "$1""#, "sh"])
        .arg(path)
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    shell.stdin.take().unwrap().write_all(text.as_bytes()).unwrap();
    assert!(shell.wait().unwrap().success());
}

pub struct Sandbox {
    pub repository: Repository,
    dir: tempfile::TempDir,
}

impl Default for Sandbox {
    fn default() -> Self {
        Self::new()
    }
}

impl Sandbox {
    /// Empty, on `main`, with Ana as the author.
    pub fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let git = Git::default();
        let made = git.command(dir.path()).args(["init", "-q"]).output().unwrap();
        assert!(made.status.success(), "{made:?}");
        let repository = Repository::find(&git, dir.path()).unwrap().unwrap();
        let sandbox = Self { repository, dir };
        for (name, value) in [
            ("user.name", "Ana"),
            ("user.email", "ana@example.com"),
            ("commit.gpgsign", "false"),
            ("core.autocrlf", "false"),
        ] {
            sandbox.git(&["config", name, value]);
        }
        sandbox.git(&["symbolic-ref", "HEAD", "refs/heads/main"]);
        sandbox
    }

    /// Its submodules may come from the disk, that Git does not allow by itself.
    pub fn with_local_submodules(mut self) -> Self {
        let git = Git::new(Self::LOCAL_GIT);
        self.repository = Repository::find(&git, self.dir.path()).unwrap().unwrap();
        self
    }

    /// Ready for Git LFS, as a computer where it was installed.
    pub fn with_large_files(self) -> Self {
        self.git(&["lfs", "install", "--local"]);
        self
    }

    pub const LOCAL_GIT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/testing/git-local");

    pub fn path(&self) -> &Path {
        self.dir.path()
    }

    pub fn read(&self, name: &str) -> String {
        fs::read_to_string(self.path().join(name)).unwrap()
    }

    /// Runs Git and returns what it wrote.
    pub fn git(&self, arguments: &[&str]) -> String {
        String::from_utf8(self.repository.run(arguments).unwrap()).unwrap()
    }

    /// Runs something that has to stop, such as a merge with conflicts.
    pub fn git_stops(&self, arguments: &[&str]) {
        self.repository.run(arguments).unwrap_err();
    }

    pub fn write(&self, name: &str, text: &str) {
        let path = self.path().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    /// Writes a file and commits it.
    pub fn commit(&self, name: &str, text: &str, message: &str) {
        self.write(name, text);
        self.git(&["add", "--", name]);
        self.git(&["commit", "-q", "-m", message]);
    }

    /// The same, and tells the hash.
    pub fn commit_hash(&self, name: &str, text: &str, message: &str) -> String {
        self.commit(name, text, message);
        self.git(&["rev-parse", "HEAD"]).trim().to_owned()
    }

    /// A program that Git runs at some moment.
    pub fn hook(&self, path: &str, script: &str) {
        program(&self.path().join(path), &format!("#!/bin/sh\n{script}\n"));
    }

    /// A bare repository as `origin`, with `main` pushed.
    pub fn with_server(&self) -> tempfile::TempDir {
        let server = tempfile::tempdir().unwrap();
        self.git(&[
            "init",
            "-q",
            "--bare",
            "--initial-branch=main",
            server.path().to_str().unwrap(),
        ]);
        self.git(&["remote", "add", "origin", server.path().to_str().unwrap()]);
        self.git(&["push", "-q", "--set-upstream", "origin", "main"]);
        server
    }

    /// Someone else with the same server, on its `main`.
    pub fn colleague(server: &Path) -> Self {
        let sandbox = Self::new();
        sandbox.git(&["config", "user.name", "Bruno"]);
        sandbox.git(&["config", "user.email", "bruno@example.com"]);
        sandbox.git(&["remote", "add", "origin", server.to_str().unwrap()]);
        sandbox.git(&["fetch", "-q", "origin"]);
        // Some computers have Git LFS ready for everything, and would bring the content at once.
        let without_lfs = ["process=", "smudge=", "required=false"];
        let without_lfs = without_lfs.map(|it| format!("filter.lfs.{it}"));
        let mut reset: Vec<_> = without_lfs.iter().flat_map(|it| ["-c", it]).collect();
        reset.extend(["reset", "-q", "--hard", "origin/main"]);
        sandbox.git(&reset);
        sandbox.git(&["branch", "-q", "--set-upstream-to=origin/main"]);
        sandbox
    }
}

/// Writes a program for the shell, that only its owner reads and runs.
pub fn script(path: &Path, text: &str) {
    program(path, &format!("#!/bin/sh\n{text}\n"));
}

/// A new key to sign with, that is gone with the test.
pub struct SshKey {
    dir: tempfile::TempDir,
}

impl Default for SshKey {
    fn default() -> Self {
        Self::new()
    }
}

impl SshKey {
    pub fn new() -> Self {
        Self::with_password("")
    }

    pub fn with_password(password: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let made = Command::new("ssh-keygen")
            .args(["-q", "-t", "ed25519", "-C", "ana", "-N", password, "-f"])
            .arg(dir.path().join("key"))
            .output()
            .unwrap();
        assert!(made.status.success(), "{made:?}");
        Self { dir }
    }

    pub fn public(&self) -> String {
        self.dir.path().join("key.pub").to_str().unwrap().to_owned()
    }

    /// Every commit from now on is signed.
    pub fn sign_with(&self, sandbox: &Sandbox) {
        sandbox.git(&["config", "gpg.format", "ssh"]);
        sandbox.git(&["config", "user.signingkey", &self.public()]);
        sandbox.git(&["config", "commit.gpgsign", "true"]);
    }

    /// Whoever has this address uses this key.
    pub fn trust(&self, sandbox: &Sandbox, email: &str) {
        let list = self.dir.path().join("allowed");
        let key = fs::read_to_string(self.public()).unwrap();
        fs::write(&list, format!("{email} {key}")).unwrap();
        sandbox.git(&["config", "gpg.ssh.allowedSignersFile", list.to_str().unwrap()]);
    }
}
