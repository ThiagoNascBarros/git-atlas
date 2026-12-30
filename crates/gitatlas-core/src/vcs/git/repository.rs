use std::{
    ffi::OsStr,
    io::Write as _,
    os::unix::ffi::OsStrExt as _,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
};

use super::{Git, GitError, Status, check, parse::parse_status, run, spawn};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Repository {
    git: Git,
    root: PathBuf,
}

/// Runs a command to the end with this in its input.
pub(super) fn finish(mut command: Command, input: &[u8]) -> Result<Vec<u8>, GitError> {
    command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = spawn(&mut command)?;
    let stdin = child.stdin.take();
    thread::scope(|scope| {
        // On the side, or else both could wait for each other forever.
        scope.spawn(move || {
            // If the command left without reading it all, its answer tells why.
            stdin.map(|mut stdin| stdin.write_all(input));
        });
        check(child.wait_with_output()?, &command)
    })
}

impl Repository {
    /// The repository that contains `folder`. `None` if there is none.
    pub fn find(git: &Git, folder: &Path) -> Result<Option<Self>, GitError> {
        // In English, to tell the reasons for a refusal apart.
        let mut command = git.command(folder);
        let command = command.env("LC_ALL", "C").args(["rev-parse", "--show-toplevel"]);
        match run(command) {
            Ok(path) => {
                let path = path.strip_suffix(b"\n").unwrap_or(&path);
                let root = PathBuf::from(OsStr::from_bytes(path));
                Ok(Some(Self { git: git.clone(), root }))
            }
            Err(GitError::Failed(text)) if text.contains("not a git repository") => Ok(None),
            Err(GitError::Failed(text)) if text.contains("dubious ownership") => {
                Err(GitError::NotYours(folder.to_path_buf()))
            }
            Err(GitError::Failed(text)) if text.contains("must be run in a work tree") => {
                Err(GitError::Failed(format!(
                    "{} é um repositório sem arquivos (bare), que o GitAtlas ainda não abre.",
                    folder.display()
                )))
            }
            Err(error) => Err(error),
        }
    }

    /// The same repository, in another of its folders.
    pub(crate) fn at(&self, root: &Path) -> Self {
        Self { git: self.git.clone(), root: root.to_path_buf() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The name of its folder.
    pub fn name(&self) -> String {
        let name = self.root.file_name().unwrap_or(self.root.as_os_str());
        name.to_string_lossy().into_owned()
    }

    pub fn git(&self) -> &Git {
        &self.git
    }

    pub(crate) fn command(&self) -> Command {
        self.git.command(&self.root)
    }

    /// For what reads commits. With `log.showSignature`, each one would run the program that checks
    /// signatures, which the repository may pick, and what it says would be in the answer.
    pub(crate) fn reader(&self) -> Command {
        let mut command = self.command();
        command.args(["-c", "log.showSignature=false"]);
        command
    }

    pub(crate) fn run<I, S>(&self, arguments: I) -> Result<Vec<u8>, GitError>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        run(self.reader().args(arguments))
    }

    pub(crate) fn finish(&self, command: Command, input: &[u8]) -> Result<Vec<u8>, GitError> {
        finish(command, input)
    }

    pub fn status(&self) -> Result<Status, GitError> {
        let arguments = ["status", "--porcelain=v2", "--branch", "-z", "--untracked-files=all"];
        let mut status = parse_status(&self.run(arguments)?);
        status.operation = self.operation()?;
        status.bisect = self.bisect()?;
        Ok(status)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::{super::testing::Sandbox, *};
    use crate::vcs::git::{Change, ChangeKind, HookWatcher, Network, OperationKind};

    fn names(changes: &[Change]) -> Vec<(&str, ChangeKind)> {
        changes.iter().map(|change| (change.path.to_str().unwrap(), change.kind)).collect()
    }

    #[test]
    fn finds_the_repository_of_a_folder_inside_it() {
        let sandbox = Sandbox::new();
        sandbox.write("a/b/c.txt", "um\n");
        let git = Git::default();
        let found = Repository::find(&git, &sandbox.path().join("a/b")).unwrap().unwrap();
        assert_eq!(found.root(), sandbox.path().canonicalize().unwrap());
        let outside = tempfile::tempdir().unwrap();
        assert_eq!(Repository::find(&git, outside.path()).unwrap(), None);
        assert!(Repository::find(&git, Path::new("/nowhere")).is_err());
    }

    #[test]
    fn a_bare_repository_is_refused_with_the_reason() {
        let dir = tempfile::tempdir().unwrap();
        let git = Git::default();
        run(git.command(dir.path()).args(["init", "-q", "--bare"])).unwrap();
        let error = Repository::find(&git, dir.path()).unwrap_err().to_string();
        assert!(error.contains("bare"), "{error}");
    }

    #[test]
    fn tells_what_changed() {
        let sandbox = Sandbox::new();
        sandbox.write("olá mundo.txt", "um\n");
        let status = sandbox.repository.status().unwrap();
        assert!(!status.has_commits);
        assert_eq!(status.branch.as_deref(), Some("main"));
        assert_eq!(names(&status.changes), [("olá mundo.txt", ChangeKind::Untracked)]);

        sandbox.commit("a.txt", &"linha\n".repeat(20), "a");
        sandbox.write("olá mundo.txt", "dois\n");
        sandbox.git(&["add", "."]);
        sandbox.write("olá mundo.txt", "três\n");
        sandbox.git(&["mv", "a.txt", "b c.txt"]);
        let status = sandbox.repository.status().unwrap();
        assert_eq!(
            names(&status.staged),
            [("b c.txt", ChangeKind::Renamed), ("olá mundo.txt", ChangeKind::Added)]
        );
        assert_eq!(status.staged[0].original.as_deref(), Some(Path::new("a.txt")));
        assert_eq!(names(&status.changes), [("olá mundo.txt", ChangeKind::Modified)]);
        assert_eq!(status.changed_files(), 2);
    }

    #[test]
    fn tells_about_a_merge_that_stopped() {
        let sandbox = Sandbox::new();
        sandbox.commit("a.txt", "base\n", "Base");
        sandbox.git(&["switch", "-q", "-c", "x"]);
        sandbox.commit("a.txt", "deles\n", "Deles");
        sandbox.git(&["switch", "-q", "main"]);
        sandbox.commit("a.txt", "nosso\n", "Nosso");
        sandbox.repository.run(["merge", "x"]).unwrap_err();
        let status = sandbox.repository.status().unwrap();
        assert_eq!(names(&status.conflicts), [("a.txt", ChangeKind::Conflicted)]);
        assert_eq!(status.operation.unwrap().kind, OperationKind::Merge);
    }

    #[test]
    fn reading_does_not_write_in_the_repository() {
        let sandbox = Sandbox::new();
        sandbox.commit("a.txt", "um\n", "Um");
        // The same text with another date: Git would refresh its index.
        sandbox.write("a.txt", "um\n");
        let index = sandbox.path().join(".git/index");
        let before = fs::metadata(&index).unwrap().modified().unwrap();
        sandbox.repository.status().unwrap();
        assert_eq!(fs::metadata(&index).unwrap().modified().unwrap(), before);
    }

    #[test]
    fn a_folder_that_left_is_not_a_missing_git() {
        let sandbox = Sandbox::new();
        let gone = sandbox.path().join("nada");
        let there = sandbox.repository.at(&gone);
        let network = Network::silent();
        let watcher = HookWatcher::default();
        let errors = [
            there.status().unwrap_err(),
            there.finish(there.command(), b"").unwrap_err(),
            network.run(&there.command()).unwrap_err(),
            watcher.run(&there.command(), b"").unwrap_err(),
        ];
        for error in errors {
            assert!(matches!(&error, GitError::FolderGone(it) if *it == gone), "{error}");
        }
    }
}
