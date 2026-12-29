//! Making the commits of a branch again on top of another place.

use std::path::PathBuf;

use super::{
    super::git::{GitError, Repository},
    Engine, Entry,
    branches::Changes,
};

/// Whatever the configuration of the user, it does what was on screen: a line of commits, without
/// moving any on its own, and no other branch goes along.
const STEADY: [&str; 6] = [
    "-c",
    "rebase.rebaseMerges=false",
    "-c",
    "rebase.autoSquash=false",
    "-c",
    "rebase.updateRefs=false",
];

impl Engine {
    /// Takes what is checked out to the top of `onto`, that the user knows as `name`. The changes
    /// that no commit has are put away and come back at the end. It may stop at a conflict.
    pub fn rebase(&self, onto: &str, name: &str) -> Result<Entry, GitError> {
        let files = self.ready_to_rebase(onto)?;
        let branch = self.repository().status()?.branch.unwrap_or_else(|| "HEAD".to_owned());
        self.perform_moving(format!("Rebasear {branch} sobre {name}"), &files, |runner| {
            runner.may_stop(|runner| {
                let arguments = ["rebase", "-q", "--merge", "--autostash", onto];
                runner.run(STEADY.into_iter().chain(arguments)).map(|_| ())
            })
        })
    }

    /// The files with changes of the user, if there is nothing in the way.
    pub(super) fn ready_to_rebase(&self, onto: &str) -> Result<Vec<PathBuf>, GitError> {
        let changes = Changes::find(self.repository(), onto)?;
        match changes.unknown_in_the_way.is_empty() {
            true => Ok(changes.known),
            false => Err(GitError::ChangesInTheWay(changes.unknown_in_the_way)),
        }
    }
}

/// The newest stash, to know if a rebase left one.
pub(super) fn newest_stash(repository: &Repository) -> Option<Vec<u8>> {
    repository.run(["rev-parse", "--verify", "-q", "refs/stash"]).ok()
}
