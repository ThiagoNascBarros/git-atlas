//! Git, always through the `git` program installed on the system, so that the user's credentials
//! and configuration apply.

mod bisect;
mod blame;
mod diff;
mod error;
mod file_log;
mod following;
mod graph;
mod hooks;
mod hunks;
mod lfs;
mod log;
mod message;
mod model;
mod network;
mod operation;
mod parse;
mod progress;
mod reflog;
mod refs;
mod repository;
mod search;
mod show;
mod signature;
mod signing;
mod stash;
mod submodules;
mod template;
#[cfg(any(test, feature = "test-support"))]
pub mod testing;
mod version;
mod watch;
mod words;
mod worktrees;

pub use bisect::{Bisect, BisectStage, Mark};
pub use blame::{Blame, BlamedCommit, BlamedLine, FileVersion};
pub use diff::{DiffSource, FileDiff, OnlyChange};
pub use error::GitError;
pub use file_log::FileRevision;
pub use following::{Following, OnlyThere, PullMode};
pub use graph::{Edge, Graph, GraphRow};
pub use hooks::{Ended, HookNews, Watcher as HookWatcher};
pub use hunks::{Block, LineAction, Lines, blocks};
pub use lfs::{Large, LargePattern};
pub use log::{HistoryPage, HistoryReader, Tips};
pub use message::{Message, Person};
pub use model::*;
pub use network::{Cancel, Network};
pub use operation::{Operation, OperationKind};
pub use progress::Progress;
pub(in crate::vcs) use reflog::UNDO;
pub use reflog::{ReflogEntry, Step};
pub use refs::{LocalBranch, References, RemoteBranch, Tag};
pub use repository::Repository;
pub use search::{Canceller, NotADate, SearchQuery, filters};
pub use show::CommitDetails;
pub use signature::{Signature, SignatureKind, Verdict};
pub use signing::SigningProblem;
pub use stash::Stash;
pub use submodules::{Distance, Submodule};
pub use template::{Conventional, TYPES, with_breaking, with_type};
pub use version::{GitVersion, MIN_SUPPORTED};
pub use watch::{Changed, Watcher};
pub use words::{ChangedWords, changed_words};
pub use worktrees::{Leaving, Worktree};

use std::{
    env,
    ffi::{OsStr, OsString},
    io,
    path::{Path, PathBuf},
    process::{Child, Command, Output, Stdio},
};

/// The `git` program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Git {
    program: OsString,
}

impl Default for Git {
    fn default() -> Self {
        Self::new("git")
    }
}

impl Git {
    pub fn new(program: impl Into<OsString>) -> Self {
        Self { program: program.into() }
    }

    pub fn program(&self) -> &OsStr {
        &self.program
    }

    /// Where the program is. `None` when the system does not find it.
    pub fn path(&self) -> Option<PathBuf> {
        let program = Path::new(&self.program);
        if program.components().count() > 1 {
            return Some(program.to_path_buf());
        }
        let folders = env::var_os("PATH")?;
        env::split_paths(&folders).map(|folder| folder.join(program)).find(|path| path.is_file())
    }

    /// Runs `git version`. Blocks: never call it on the interface's thread.
    pub fn version(&self) -> Result<GitVersion, GitError> {
        let output = output(Command::new(&self.program).arg("version"))?;
        let text = String::from_utf8_lossy(&output.stdout);
        GitVersion::parse(&text).ok_or_else(|| GitError::Unexpected(text.trim().to_owned()))
    }

    /// A command that asks nothing, runs no program the repository picked and takes paths as they
    /// are written.
    fn command(&self, folder: &Path) -> Command {
        let mut command = Command::new(&self.program);
        command
            .current_dir(folder)
            // A downloaded repository must not be able to pick a program to run just by being
            // opened.
            .args(["-c", "core.fsmonitor=false"])
            .env("GIT_TERMINAL_PROMPT", "0")
            // Reading must not write in `.git`.
            .env("GIT_OPTIONAL_LOCKS", "0")
            .env("GIT_LITERAL_PATHSPECS", "1")
            // Without this, a commit would open the terminal text editor in some cases.
            .env("GIT_EDITOR", "true")
            .stdin(Stdio::null());
        // Left by who started the app, such as a hook, they would point to another repository.
        for variable in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_PREFIX"] {
            command.env_remove(variable);
        }
        command
    }
}

fn spawn(command: &mut Command) -> Result<Child, GitError> {
    command.spawn().map_err(|error| spawn_error(error, command))
}

fn output(command: &mut Command) -> Result<Output, GitError> {
    command.output().map_err(|error| spawn_error(error, command))
}

fn spawn_error(error: io::Error, command: &Command) -> GitError {
    // The system says the same when what is not there is the folder.
    let gone = command.get_current_dir().filter(|folder| !folder.exists());
    match (error.kind(), gone) {
        (io::ErrorKind::NotFound, Some(folder)) => GitError::FolderGone(folder.to_owned()),
        (io::ErrorKind::NotFound, None) => GitError::NotFound,
        _ => GitError::Io(error),
    }
}

fn check(output: Output) -> Result<Vec<u8>, GitError> {
    match output.status.success() {
        true => Ok(output.stdout),
        false => Err(match message(&output) {
            text if lacks_lfs(&text) => GitError::LfsMissing,
            text => GitError::Failed(text),
        }),
    }
}

/// Git was asked for it, or the repository has files that go through it.
fn lacks_lfs(text: &str) -> bool {
    ["'lfs' is not a git command", "git-lfs: not found", "git-lfs: command not found"]
        .iter()
        .any(|it| text.contains(it))
}

fn message(output: &Output) -> String {
    // Some errors, like "nothing to commit", go to standard output.
    let text = if output.stderr.is_empty() { &output.stdout } else { &output.stderr };
    String::from_utf8_lossy(text).trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::{Git, GitError};

    #[test]
    fn a_missing_program_is_its_own_error() {
        let git = Git::new("/nowhere/git");
        assert!(matches!(git.version(), Err(GitError::NotFound)));
    }

    #[test]
    fn a_program_that_is_not_git_is_refused() {
        assert!(matches!(Git::new("echo").version(), Err(GitError::Unexpected(_))));
    }

    #[test]
    fn reads_the_installed_git() {
        assert!(Git::default().version().unwrap().major >= 2);
    }
}
