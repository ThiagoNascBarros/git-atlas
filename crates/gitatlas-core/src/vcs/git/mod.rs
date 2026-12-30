//! Git, always through the `git` program installed on the system, so that the user's credentials
//! and configuration apply.

mod address;
mod askpass;
mod bisect;
mod blame;
mod compare;
mod conflicts;
mod create;
mod credentials;
mod diff;
mod error;
mod file_log;
mod flow;
mod following;
mod graph;
mod hooks;
mod hunks;
mod joining;
mod lfs;
mod log;
mod merge;
mod message;
mod model;
mod network;
mod operation;
mod parse;
mod progress;
mod rebase;
mod reflog;
mod refs;
mod remake;
mod remotes;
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
mod tools;
mod version;
mod watch;
mod words;
mod worktrees;

pub(crate) use address::without_hidden;
pub use address::{check_address, name_in, without_password};
pub use askpass::{Askpass, Question, Reply, Request, SOCKET, ask};
pub use bisect::{Bisect, BisectStage, Mark};
pub use blame::{Blame, BlamedCommit, BlamedLine, FileVersion};
pub use compare::Comparison;
pub(crate) use conflicts::Stage;
pub use conflicts::{ConflictFile, ConflictKind, SideNames, Versions};
pub use create::{Ignore, License, NewRepository};
pub use credentials::Keeper;
pub use diff::{DiffSource, FileDiff, OnlyChange};
pub use error::GitError;
pub use file_log::FileRevision;
pub(crate) use flow::ReceiverState;
pub use flow::{FinishPlan, Flow, FlowKind, FlowOrigin, Receiver};
pub use following::{Following, OnlyThere, PullMode};
pub use graph::{Edge, Graph, GraphRow};
pub use hooks::{Ended, HookNews, Watcher as HookWatcher};
pub use hunks::{Block, LineAction, Lines, blocks};
pub use joining::MergePreview;
pub use lfs::{Large, LargePattern};
pub use log::{HistoryPage, HistoryReader, Tips};
pub use merge::{Merge, MergeSide, Pick, Picked, Region, RegionKind};
pub use message::{Message, Person, Trailers};
pub use model::*;
pub(crate) use network::explain;
pub use network::{Cancel, Network};
pub use operation::{Operation, OperationKind};
pub use progress::Progress;
pub use rebase::{RebaseDraft, RebasePlan, Replayed};
pub(in crate::vcs) use reflog::UNDO;
pub use reflog::{ReflogEntry, Step};
pub use refs::{LocalBranch, References, RemoteBranch, Tag};
pub use remake::{Piece, PieceKind, PieceLine, Pieces, RemakePlan, SplitDraft};
pub use remotes::Remote;
pub use repository::Repository;
pub use search::{Canceller, NotADate, SearchQuery, filters};
pub use show::CommitDetails;
pub use signature::{Signature, SignatureKind, Verdict};
pub use signing::SigningProblem;
pub use stash::Stash;
pub use submodules::{Distance, Submodule};
pub use template::{Conventional, TYPES, split_type, with_breaking, with_type, without_type};
pub(crate) use tools::Compared;
pub use version::{GitVersion, MIN_SUPPORTED};
pub use watch::{Changed, Watcher};
pub use words::{ChangedWords, changed_words};
pub use worktrees::{Leaving, Worktree};

use std::{
    ffi::{OsStr, OsString},
    io,
    path::{Path, PathBuf},
    process::{Child, Command, Output, Stdio},
};

use crate::support::program;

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
        program::find(&self.program)
    }

    /// Runs `git version`. Blocks: never call it on the interface's thread.
    pub fn version(&self) -> Result<GitVersion, GitError> {
        let output = output(Command::new(&self.program).arg("version"))?;
        let text = String::from_utf8_lossy(&output.stdout);
        GitVersion::parse(&text).ok_or_else(|| GitError::Unexpected(text.trim().to_owned()))
    }

    /// What is configured for a folder, or for all of them when it is in no repository.
    pub(crate) fn config(&self, folder: &Path, name: &str) -> Option<String> {
        let output = self.command(folder).args(["config", "--get", name]).output().ok()?;
        let text = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        (output.status.success() && !text.is_empty()).then_some(text)
    }

    /// A command that asks nothing, runs no program the repository picked and takes paths as they
    /// are written.
    pub(crate) fn command(&self, folder: &Path) -> Command {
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

/// Runs it to the end.
fn run(command: &mut Command) -> Result<Vec<u8>, GitError> {
    let output = output(command)?;
    check(output, command)
}

fn spawn_error(error: io::Error, command: &Command) -> GitError {
    // The system says the same when what is not there is the folder.
    match (error.kind(), gone(command)) {
        (io::ErrorKind::NotFound, Some(folder)) => GitError::FolderGone(folder.to_owned()),
        (io::ErrorKind::NotFound, None) => GitError::NotFound,
        _ => GitError::Io(error),
    }
}

/// The folder where it runs, when it is not there any more.
fn gone(command: &Command) -> Option<&Path> {
    command.get_current_dir().filter(|folder| !folder.exists())
}

fn check(output: Output, command: &Command) -> Result<Vec<u8>, GitError> {
    if output.status.success() {
        return Ok(output.stdout);
    }
    // It may leave while Git runs, that says it in the language of the system.
    if let Some(folder) = gone(command) {
        return Err(GitError::FolderGone(folder.to_owned()));
    }
    Err(match message(&output) {
        text if lacks_lfs(&text) => GitError::LfsMissing,
        text => GitError::Failed(text),
    })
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
    use super::{Command, Git, GitError, run};

    #[test]
    fn a_missing_program_is_its_own_error() {
        let git = Git::new("/nowhere/git");
        assert!(matches!(git.version(), Err(GitError::NotFound)));
    }

    #[test]
    fn a_folder_that_leaves_while_git_runs_is_its_own_error() {
        let folder = tempfile::tempdir().unwrap();
        let mut command = Command::new("sh");
        command.current_dir(&folder).args(["-c", "rmdir \"$PWD\"; exit 128"]);
        assert!(matches!(run(&mut command), Err(GitError::FolderGone(it)) if it == folder.path()));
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
