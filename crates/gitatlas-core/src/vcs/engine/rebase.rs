//! Making the commits of a branch again on top of another place.

use std::path::PathBuf;

use super::{
    super::git::{GitError, GitVersion, Repository},
    Engine, Entry,
    branches::Changes,
    rewrite::Rewritten,
};

/// Whatever the configuration of the user, it does what was on screen: a line of commits, without
/// moving any on its own, and no other branch goes along.
const STEADY: [&str; 8] = [
    "-c",
    "rebase.rebaseMerges=false",
    "-c",
    "rebase.autoSquash=false",
    "-c",
    "rebase.updateRefs=false",
    // Of what someone may forget in a text, which nobody edits here. A commit with another message
    // is another commit, that Git would not find in the list.
    "-c",
    "rebase.missingCommitsCheck=ignore",
];

/// The first one that can be told what to do with a commit that has nothing left. The ones before it
/// keep it.
const CAN_DROP_EMPTY: GitVersion = GitVersion::new(2, 26, 0);

/// What happens to a commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StepAction {
    Keep,
    /// With this message.
    Reword(String),
    /// Goes inside of the one before it, that keeps its message.
    Join,
    Drop,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    /// The hash of the commit.
    pub commit: String,
    pub action: StepAction,
}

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

    /// Makes these commits on top of `onto`, starting with the first one, in place of what is
    /// checked out, that was `tip` when they were arranged. It may stop at a conflict.
    pub fn rebase_steps(
        &self,
        onto: &str,
        name: &str,
        tip: &str,
        steps: &[Step],
    ) -> Result<Entry, GitError> {
        let mut kept = steps.iter().filter(|it| it.action != StepAction::Drop);
        if kept.next().is_some_and(|it| it.action == StepAction::Join) {
            return Err(GitError::NothingToJoin);
        }
        let files = self.ready_to_rebase(onto)?;
        let repository = self.repository();
        let branch = repository.status()?.branch.unwrap_or_else(|| "HEAD".to_owned());
        let label = format!("Rebase interativo de {branch} sobre {name}");
        self.perform_moving(label, &files, |runner| {
            let now = runner.repository().run(["rev-parse", "HEAD"])?;
            if String::from_utf8_lossy(&now).trim() != tip {
                return Err(GitError::BranchMoved);
            }
            let mut list = String::new();
            for Step { commit, action } in steps {
                let line = match action {
                    StepAction::Keep => format!("pick {commit}\n"),
                    // A commit that is already the way it has to be. Git would open an editor for
                    // the message, also when someone goes on from the terminal.
                    StepAction::Reword(message) => {
                        let found = Rewritten::read(runner.repository(), commit)?;
                        format!("pick {}\n", found.with_message(runner, message)?.write(runner)?)
                    }
                    StepAction::Join => format!("fixup {commit}\n"),
                    StepAction::Drop => format!("drop {commit}\n"),
                };
                list.push_str(&line);
            }
            if list.is_empty() {
                list.push_str("noop\n");
            }
            // What `onto` already has goes away, as in the other rebase. Not when commits are joined:
            // without the one that receives, the others would go into the last one of `onto`.
            let joins = steps.iter().any(|it| it.action == StepAction::Join);
            let empty = match runner.repository().git().version()? {
                version if version < CAN_DROP_EMPTY => None,
                _ if joins => Some("--empty=keep"),
                _ => Some("--empty=drop"),
            };
            runner.may_stop(|runner| {
                let arguments = ["rebase", "-q", "-i", "--autostash", "--keep-empty"];
                let arguments = STEADY.into_iter().chain(arguments).chain(empty).chain([onto]);
                runner.run_with_steps(arguments, &list).map(|_| ())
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
