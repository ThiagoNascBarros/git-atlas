//! Git, always through the `git` program installed on the system, so that the user's credentials
//! and configuration apply.

mod address;
mod askpass;
mod compare;
mod conflicts;
mod create;
mod credentials;
mod diff;
mod error;
mod flow;
mod following;
mod graph;
mod hunks;
mod joining;
mod log;
mod merge;
mod message;
mod model;
mod network;
mod operation;
mod parse;
mod progress;
mod rebase;
mod refs;
mod remake;
mod remotes;
mod repository;
mod search;
mod show;
mod stash;
mod template;
#[cfg(any(test, feature = "test-support"))]
pub mod testing;
mod tools;
mod version;
mod watch;
mod words;

pub(crate) use address::without_hidden;
pub use address::{check_address, name_in, without_password};
pub use askpass::{Askpass, Question, Reply, Request, SOCKET, ask};
pub use compare::Comparison;
pub(crate) use conflicts::Stage;
pub use conflicts::{ConflictFile, ConflictKind, SideNames, Versions};
pub use create::{Ignore, License, NewRepository};
pub use credentials::Keeper;
pub use diff::{DiffSource, FileDiff, OnlyChange};
pub use error::GitError;
pub(crate) use flow::ReceiverState;
pub use flow::{FinishPlan, Flow, FlowKind, FlowOrigin, Receiver};
pub use following::{Following, OnlyThere, PullMode};
pub use graph::{Edge, Graph, GraphRow};
pub use hunks::{Block, LineAction, Lines, blocks};
pub use joining::MergePreview;
pub use log::{HistoryPage, HistoryReader};
pub use merge::{Merge, MergeSide, Pick, Picked, Region, RegionKind};
pub use message::{Message, Person, Trailers};
pub use model::*;
pub(crate) use network::explain;
pub use network::{Cancel, Network};
pub use operation::{Operation, OperationKind};
pub use progress::Progress;
pub use rebase::{RebaseDraft, RebasePlan, Replayed};
pub use refs::{LocalBranch, References, RemoteBranch, Tag};
pub use remake::{Piece, PieceKind, PieceLine, Pieces, RemakePlan, SplitDraft};
pub use remotes::Remote;
pub use repository::Repository;
pub use search::{Canceller, NotADate, SearchQuery, filters};
pub use show::CommitDetails;
pub use stash::Stash;
pub use template::{Conventional, TYPES, split_type, with_breaking, with_type, without_type};
pub(crate) use tools::Compared;
pub use version::{GitVersion, MIN_SUPPORTED};
pub use watch::{Changed, Watcher};
pub use words::{ChangedWords, changed_words};

use std::{
    ffi::{OsStr, OsString},
    io,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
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
        let output = Command::new(&self.program).arg("version").output().map_err(spawn_error)?;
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

fn spawn_error(error: io::Error) -> GitError {
    match error.kind() {
        io::ErrorKind::NotFound => GitError::NotFound,
        _ => GitError::Io(error),
    }
}

fn check(output: io::Result<Output>) -> Result<Vec<u8>, GitError> {
    let output = output.map_err(spawn_error)?;
    match output.status.success() {
        true => Ok(output.stdout),
        false => Err(GitError::Failed(message(&output))),
    }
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
