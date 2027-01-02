//! Makes commits.

use super::{
    super::git::{GitError, HookWatcher},
    Engine, Entry, Runner, runner,
};

/// What is staged, about to be a commit.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NewCommit {
    pub message: String,
    /// In place of the last commit.
    pub amend: bool,
    /// Whatever the configuration says about signatures.
    pub unsigned: bool,
    /// Whatever the hooks of the repository would say.
    pub no_hooks: bool,
}

impl Engine {
    /// Commits what is staged. `amend` replaces the last commit.
    pub fn commit(&self, message: &str, amend: bool) -> Result<Entry, GitError> {
        self.commit_with(&NewCommit { message: message.to_owned(), amend, ..NewCommit::default() })
    }

    pub fn commit_with(&self, commit: &NewCommit) -> Result<Entry, GitError> {
        self.commit_watched(commit, &HookWatcher::default())
    }

    /// The same, while someone watches the hooks and may stop them.
    pub fn commit_watched(
        &self,
        commit: &NewCommit,
        watcher: &HookWatcher,
    ) -> Result<Entry, GitError> {
        let NewCommit { message, amend, .. } = commit;
        let title = message.lines().next().unwrap_or_default();
        let label = match amend {
            false => format!("Commit: {title}"),
            true => format!("Corrigir commit: {title}"),
        };
        self.perform(label, &[], |runner| commit_in(runner, commit, watcher))
    }
}

/// Commits what is staged as part of something else, such as the end of a merge.
pub(super) fn commit(runner: &mut Runner<'_>, message: &str, amend: bool) -> Result<(), GitError> {
    let commit = NewCommit { message: message.to_owned(), amend, ..NewCommit::default() };
    commit_in(runner, &commit, &HookWatcher::default())
}

fn commit_in(
    runner: &mut Runner<'_>,
    commit: &NewCommit,
    watcher: &HookWatcher,
) -> Result<(), GitError> {
    let NewCommit { message, amend, unsigned, no_hooks } = commit;
    let repository = runner.repository();
    if !repository.run(["ls-files", "--unmerged"])?.is_empty() {
        return Err(GitError::ConflictsLeft);
    }
    let mut arguments = Vec::new();
    if *no_hooks {
        // `--no-verify` alone leaves `prepare-commit-msg` and `post-commit`.
        arguments.extend(["-c", "core.hooksPath=/dev/null"]);
    }
    arguments.extend(["commit", "-q", "-F", "-"]);
    let options = [(*amend, "--amend"), (*unsigned, "--no-gpg-sign"), (*no_hooks, "--no-verify")];
    arguments.extend(options.iter().filter(|(is_on, _)| *is_on).map(|(_, name)| *name));
    let ended = runner.run_watched(&arguments, message.as_bytes(), watcher)?;
    if ended.code == Some(0) {
        return Ok(());
    }
    let output = ended.said.trim_end().to_owned();
    if let Some((hook, code)) = ended.refused {
        return Err(GitError::HookRefused { hook, code, output });
    }
    // Git answers in the language of the system, so the reason comes from asking again.
    if repository.run(["var", "GIT_COMMITTER_IDENT"]).is_err() {
        return Err(GitError::IdentityMissing);
    }
    if !amend && repository.run(["diff", "--cached", "--quiet"]).is_ok() {
        return Err(GitError::NothingToCommit);
    }
    let error = runner::failed(output.trim().to_owned());
    match error {
        // It leaves with 1 when it was told no, and with 128 when it could not go on.
        GitError::Failed(output)
            if ended.code == Some(128) && !unsigned && repository.signs_commits() =>
        {
            Err(GitError::NotSigned { problem: repository.signing_problem(), output })
        }
        error => Err(error),
    }
}
