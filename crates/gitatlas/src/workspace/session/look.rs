//! What is read of a repository each time something changes in it.

use std::collections::BTreeSet;

use gitatlas_core::{
    config::GraphFilter,
    vcs::git::{Changed, GitError, PullMode, References, Repository, Stash, Status, Tips},
};
use jiff::Timestamp;

use super::network::read_server;

/// What the list of commits depends on. While it is the same, so is the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct HistoryOf {
    pub head: Option<String>,
    pub tips: Tips,
    /// Where the tips are now.
    pub commits: BTreeSet<String>,
    pub has_local_changes: bool,
    pub stashes: Vec<Stash>,
}

impl HistoryOf {
    pub fn new(references: &References, filter: &GraphFilter, has_local_changes: bool) -> Self {
        let filter = filter.existing(references);
        let local = references.local.iter().map(|branch| &branch.hash);
        let remote = references.remote.iter().map(|branch| &branch.hash);
        let commits = local.chain(remote).chain(references.tags.iter().map(|tag| &tag.hash));
        // Without what is checked out, there is nowhere to put its changes.
        let has_head = filter.has_head(references);
        Self {
            head: references.head.clone().filter(|_| has_head),
            tips: filter.tips(references),
            commits: commits.cloned().collect(),
            has_local_changes: has_local_changes && has_head,
            stashes: if filter.has_stashes() { references.stashes.clone() } else { Vec::new() },
        }
    }
}

/// What changed since the last look.
#[derive(Default)]
pub(super) struct News {
    pub status: Option<Status>,
    pub references: Option<(String, References)>,
    pub server: Option<(Option<Timestamp>, PullMode)>,
}

/// `branch` is the one that is checked out, as far as it is known.
pub(super) fn look(
    repository: &Repository,
    changed: &Changed,
    known: &str,
    branch: Option<&str>,
) -> Result<News, GitError> {
    let mut news = News::default();
    if changed.files {
        news.status = Some(repository.status()?);
    }
    if changed.references {
        let branch = news.status.as_ref().map_or(branch, |status| status.branch.as_deref());
        news.server = Some(read_server(repository, branch));
        // Before the references: if they change in between, the next look sees it.
        let state = repository.references_state()?;
        if state != known {
            news.references = Some((state, repository.references()?));
        }
    }
    Ok(news)
}
