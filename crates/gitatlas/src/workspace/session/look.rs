//! What is read of a repository each time something changes in it.

use std::collections::BTreeSet;

use gitatlas_core::vcs::git::{Changed, GitError, PullMode, References, Repository, Stash, Status};
use jiff::Timestamp;

use super::network::read_server;

/// What the list of commits depends on. While it is the same, so is the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct HistoryOf {
    pub head: Option<String>,
    pub tips: BTreeSet<String>,
    pub has_local_changes: bool,
    pub stashes: Vec<Stash>,
}

impl HistoryOf {
    pub fn new(references: &References, has_local_changes: bool) -> Self {
        let local = references.local.iter().map(|branch| &branch.hash);
        let remote = references.remote.iter().map(|branch| &branch.hash);
        let tips = local.chain(remote).chain(references.tags.iter().map(|tag| &tag.hash));
        Self {
            head: references.head.clone(),
            tips: tips.cloned().collect(),
            has_local_changes,
            stashes: references.stashes.clone(),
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
