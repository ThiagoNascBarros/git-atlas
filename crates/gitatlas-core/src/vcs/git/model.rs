//! Public Git types: changes, commits and what is checked out.

use std::{collections::HashSet, path::PathBuf};

use jiff::Timestamp;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeKind {
    Modified,
    Added,
    Deleted,
    Renamed,
    Untracked,
    Conflicted,
}

impl ChangeKind {
    pub fn letter(self) -> &'static str {
        match self {
            Self::Modified => "M",
            Self::Added | Self::Untracked => "A",
            Self::Deleted => "D",
            Self::Renamed => "R",
            Self::Conflicted => "!",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    /// Relative to the repository root.
    pub path: PathBuf,
    /// Old name, when it was renamed.
    pub original: Option<PathBuf>,
    pub kind: ChangeKind,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Status {
    /// `None` outside a branch, like after checking out a commit.
    pub branch: Option<String>,
    pub has_commits: bool,
    pub upstream: Option<String>,
    /// Commits that only exist here.
    pub ahead: usize,
    /// Commits that only exist on the server.
    pub behind: usize,
    pub staged: Vec<Change>,
    pub changes: Vec<Change>,
    pub conflicts: Vec<Change>,
    /// A merge or the like that stopped halfway.
    pub operation: Option<super::Operation>,
    /// A search for the commit that brought an error.
    pub bisect: Option<super::Bisect>,
}

impl Status {
    /// How many files changed. One that is only staged in part counts once.
    pub fn changed_files(&self) -> usize {
        let all = [&self.staged, &self.changes, &self.conflicts].into_iter().flatten();
        all.map(|change| &change.path).collect::<HashSet<_>>().len()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Commit {
    pub hash: String,
    /// More than one for a merge, and none for the first commit.
    pub parents: Vec<String>,
    pub author: String,
    pub email: String,
    /// When it was written.
    pub time: Timestamp,
    /// The first line of the message.
    pub subject: String,
}

impl Commit {
    pub fn short_hash(&self) -> &str {
        self.hash.get(..7).unwrap_or(&self.hash)
    }
}
