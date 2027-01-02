//! A repository in a temporary folder, for the tests of this crate and of the interface.
#![allow(clippy::unwrap_used, reason = "only the tests use it")]

use std::{fs, io::Write as _, path::Path, process::Stdio};

use super::{Git, Repository};

/// Writes a program that the test then runs.
///
/// Another process does the writing. A file this one has open is inherited by what the other
/// tests start at that moment, and the system refuses to run it: "Text file busy".
pub fn program(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut shell = std::process::Command::new("sh")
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
        sandbox.git(&["reset", "-q", "--hard", "origin/main"]);
        sandbox.git(&["branch", "-q", "--set-upstream-to=origin/main"]);
        sandbox
    }
}
