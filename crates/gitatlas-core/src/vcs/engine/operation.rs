//! An operation that stopped halfway: going on, leaving a step out, and going back to the start.

use std::fs;

use serde::{Deserialize, Serialize};

use super::{
    super::git::{GitError, OperationKind},
    Engine, Entry, How,
    commit::commit,
    copies::Copies,
    journal::Journal,
    state::{Delta, State},
};

/// An operation that is halfway, so that it can be undone in a single go once it ends.
#[derive(Debug, Serialize, Deserialize)]
pub struct Started {
    origin: String,
    /// The first entry about it.
    id: u64,
    label: String,
    /// How everything was. `None` when it started outside of the app, that did not see it.
    pub(super) before: Option<State>,
}

impl Engine {
    /// Keeps what it takes to go back when an operation starts, and joins its entries when it ends.
    /// Returns what is still missing for a cancelled one to be as it was: the index or, when it did
    /// more than what stopped, all of that.
    pub(super) fn follow_operation(
        &self,
        journal: &Journal,
        copies: &Copies,
        (before, after): (State, &State),
        how: How,
        entry: &mut Entry,
    ) -> Result<Option<Delta>, GitError> {
        let now = before.origin();
        let started = journal.started().filter(|it| Some(&it.origin) == now.as_ref());
        match (now, after.origin()) {
            (None, None) => {}
            (None, Some(origin)) => {
                let (id, label) = (entry.id, entry.label.clone());
                journal.start(&Started { origin, id, label, before: Some(before) })?;
            }
            (Some(_), Some(origin)) => {
                if started.is_none() {
                    let (id, label) = (entry.id, entry.label.clone());
                    journal.start(&Started { origin, id, label, before: None })?;
                }
            }
            (Some(_), None) => {
                journal.end();
                fs::remove_dir_all(self.merge_drafts()).ok();
                let started_id = started.as_ref().map(|it| it.id);
                entry.since = Some(started_id.unwrap_or(entry.id));
                match started.and_then(|it| Some((it.before?, it.label))) {
                    Some((start, label)) => {
                        let after = State::read_after(&self.repository, &start.files(), copies)?;
                        // What it did before stopping is also of the operation.
                        let first = started_id.and_then(|id| journal.entry(id));
                        let mine = first.map(|it| &it.delta).into_iter().chain([&entry.delta]);
                        let start = start.with_others(&after, mine);
                        let delta = start.delta(&after, true);
                        entry.delta = Default::default();
                        if how != How::Cancelling {
                            entry.before = start.digest();
                            entry.can_undo = true;
                            entry.label = label;
                            entry.delta = delta;
                        } else if delta.is_only_index() && !delta.is_empty()
                            || delta.has_references()
                        {
                            // A rebase puts the changes back, but not what was ready to commit. And
                            // finishing a release has already joined another branch.
                            entry.after = start.digest();
                            return Ok(Some(delta));
                        }
                    }
                    // Nobody knows the start, so there is nothing to undo.
                    None if how == How::Cancelling => entry.delta = Default::default(),
                    None => {}
                }
            }
        }
        Ok(None)
    }

    /// Goes on after the conflicts were solved. It may stop again, at another commit. `message` is
    /// for the commit, in place of the one that Git suggests.
    pub fn continue_operation(&self, message: Option<&str>) -> Result<Entry, GitError> {
        let kind = self.halfway()?;
        let verb = if kind == OperationKind::Merge { "Concluir" } else { "Continuar" };
        self.perform_moving(format!("{verb} {}", kind.name()), &[], |runner| {
            let repository = runner.repository();
            let operation = repository.operation()?.ok_or(GitError::NoOperation)?;
            if !repository.run(["ls-files", "--unmerged"])?.is_empty() {
                return Err(GitError::ConflictsLeft);
            }
            let suggested = operation.message.as_deref();
            let message = message.map(str::trim).filter(|it| !it.is_empty());
            if matches!(operation.kind, OperationKind::Rebase { .. }) {
                if repository.run(["diff", "--quiet", "--ignore-submodules"]).is_err() {
                    return Err(GitError::UnstagedLeft);
                }
                let arguments = ["rebase", "--continue"];
                return runner.may_stop(|runner| {
                    match message.filter(|it| Some(*it) != suggested && !operation.is_paused) {
                        Some(message) => runner.run_with_message(arguments, message),
                        None => runner.run(arguments),
                    }
                    .map(|_| ())
                });
            }
            runner.may_stop(|runner| {
                if !operation.is_paused {
                    let message = message.or(suggested).unwrap_or(operation.kind.name());
                    commit(runner, message, false).map_err(|error| match error {
                        GitError::NothingToCommit => GitError::EmptyStep,
                        error => error,
                    })?;
                }
                // The commit was the end of it, unless there are others.
                match runner.repository().operation()? {
                    Some(_) => runner.run([operation.kind.name(), "--continue"]).map(|_| ()),
                    None => Ok(()),
                }
            })
        })
    }

    /// Leaves out the commit where it stopped, and goes on. It may stop again.
    pub fn skip_step(&self) -> Result<Entry, GitError> {
        self.halfway()?;
        self.perform_moving("Pular commit", &[], |runner| {
            let operation = runner.repository().operation()?.ok_or(GitError::NoOperation)?;
            runner.may_stop(|runner| match operation.kind {
                OperationKind::Merge => Err(GitError::NoOperation),
                OperationKind::Rebase { .. } => runner.run(["rebase", "--skip"]).map(|_| ()),
                // `--skip` only came in Git 2.23.
                OperationKind::CherryPick | OperationKind::Revert => {
                    runner.run(["reset", "-q", "--merge"])?;
                    match runner.repository().operation()? {
                        Some(_) => runner.run([operation.kind.name(), "--continue"]).map(|_| ()),
                        None => Ok(()),
                    }
                }
            })
        })
    }

    /// Goes back to how it was before the operation. What was solved is lost.
    pub fn cancel_operation(&self) -> Result<Entry, GitError> {
        let name = self.halfway()?.name();
        self.perform_with(format!("Abortar {name}"), &[], How::Cancelling, |runner| {
            runner.run([name, "--abort"]).map(|_| ())
        })
    }

    fn halfway(&self) -> Result<OperationKind, GitError> {
        Ok(self.repository().operation()?.ok_or(GitError::NoOperation)?.kind)
    }
}
