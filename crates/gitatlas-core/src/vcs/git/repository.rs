use std::{
    ffi::OsStr,
    io::Write as _,
    os::unix::ffi::OsStrExt as _,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    thread,
};

use super::{Git, GitError, Status, check, parse::parse_status, spawn_error};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Repository {
    git: Git,
    root: PathBuf,
}

impl Repository {
    /// The repository that contains `folder`. `None` if there is none.
    pub fn find(git: &Git, folder: &Path) -> Result<Option<Self>, GitError> {
        // In English, to tell the reasons for a refusal apart.
        let mut command = git.command(folder);
        let output = command.env("LC_ALL", "C").args(["rev-parse", "--show-toplevel"]).output();
        match check(output) {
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
        check(self.reader().args(arguments).output())
    }

    /// Runs a command to the end with this in its input.
    pub(crate) fn finish(&self, command: Command, input: &[u8]) -> Result<Vec<u8>, GitError> {
        check(Ok(self.answer(command, input)?))
    }

    /// The same, also for who wants to know how it ended.
    pub(crate) fn answer(&self, mut command: Command, input: &[u8]) -> Result<Output, GitError> {
        command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = command.spawn().map_err(spawn_error)?;
        let stdin = child.stdin.take();
        thread::scope(|scope| {
            // On the side, or else both could wait for each other forever.
            scope.spawn(move || {
                // If the command left without reading it all, its answer tells why.
                stdin.map(|mut stdin| stdin.write_all(input));
            });
            child.wait_with_output().map_err(spawn_error)
        })
    }

    pub fn status(&self) -> Result<Status, GitError> {
        let arguments = ["status", "--porcelain=v2", "--branch", "-z", "--untracked-files=all"];
        let mut status = parse_status(&self.run(arguments)?);
        status.operation = self.operation()?;
        Ok(status)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::{super::testing::Sandbox, *};
    use crate::vcs::git::{Change, ChangeKind, OperationKind};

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
        check(git.command(dir.path()).args(["init", "-q", "--bare"]).output()).unwrap();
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
}
