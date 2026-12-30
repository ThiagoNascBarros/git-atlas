use std::{ffi::OsStr, path::PathBuf};

use serde::{Deserialize, Serialize};

use super::{
    super::git::{Ended, GitError, HookWatcher, Repository, without_password},
    NewWorktree,
    submodules::Inner,
};

/// The journal keeps the start of what a command reads. The rest would only fill the disk.
const MOST_INPUT: usize = 4_000;

/// One command, as someone could type it in the folder of the repository.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Command {
    pub line: String,
    /// What it read from its input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<String>,
}

impl From<&std::process::Command> for Command {
    fn from(git: &std::process::Command) -> Self {
        let line = git.get_args().fold("git".to_owned(), |line, argument| {
            line + " " + &quoted(&without_password(&argument.to_string_lossy()))
        });
        Self { line, input: None }
    }
}

/// Runs Git and remembers each command.
pub struct Runner<'a> {
    repository: &'a Repository,
    commands: Vec<Command>,
    /// Came with a branch of its own.
    pub(super) worktree: Option<NewWorktree>,
    /// Is about to leave.
    pub(super) inner: Option<(PathBuf, Inner)>,
    /// Why Git stopped, when it left something halfway, or something to know when it did not.
    notice: Option<String>,
}

impl<'a> Runner<'a> {
    pub(super) fn new(repository: &'a Repository) -> Self {
        Self { repository, commands: Vec::new(), worktree: None, inner: None, notice: None }
    }

    pub(super) fn into_commands(self) -> Vec<Command> {
        self.commands
    }

    pub(super) fn take_notice(&mut self) -> Option<String> {
        self.notice.take()
    }

    /// Something for the user to know, though it all worked.
    pub(super) fn tell(&mut self, notice: String) {
        self.notice = Some(notice);
    }

    /// Runs what may stop halfway, such as a merge. Stopping with conflicts to solve, or further
    /// than it was, is not a failure: undoing it would leave Git lost.
    pub fn may_stop(
        &mut self,
        act: impl FnOnce(&mut Self) -> Result<(), GitError>,
    ) -> Result<(), GitError> {
        let place = |repository: &Repository| {
            let commit = repository.run(["rev-parse", "--verify", "-q", "HEAD"]).ok();
            Ok::<_, GitError>((repository.operation()?, commit))
        };
        let repository = self.repository;
        let before = place(repository)?;
        let error = match act(self) {
            Err(error @ (GitError::Failed(_) | GitError::Busy(_))) => error,
            other => return other,
        };
        let has_conflicts = !repository.run(["ls-files", "--unmerged"])?.is_empty();
        let after = place(repository)?;
        if after == before && !has_conflicts || after.0.is_none() && before.0.is_none() {
            return Err(error);
        }
        self.notice = (!has_conflicts).then(|| without_hints(&error.to_string()));
        Ok(())
    }

    /// To read from it. What writes goes through [`Self::run`].
    pub fn repository(&self) -> &'a Repository {
        self.repository
    }

    pub fn run<S: AsRef<OsStr>>(
        &mut self,
        arguments: impl IntoIterator<Item = S>,
    ) -> Result<Vec<u8>, GitError> {
        self.start(self.repository.command(), arguments, None)
    }

    /// The same, while someone watches the hooks.
    pub(super) fn run_watched(
        &mut self,
        arguments: &[&str],
        input: &[u8],
        watcher: &HookWatcher,
    ) -> Result<Ended, GitError> {
        let mut command = self.repository.command();
        command.args(arguments);
        self.commands.push(Command { input: Some(start_of(input)), ..Command::from(&command) });
        watcher.run(&command, input)
    }

    /// Tells what was written without Git.
    pub(super) fn note(&mut self, line: &str, input: &[u8]) {
        self.commands.push(Command { line: line.to_owned(), input: Some(start_of(input)) });
    }

    /// Runs a command that takes patterns in place of paths, as `git stash` does by itself.
    pub fn run_with_patterns<S: AsRef<OsStr>>(
        &mut self,
        arguments: impl IntoIterator<Item = S>,
    ) -> Result<Vec<u8>, GitError> {
        let mut command = self.repository.command();
        command.env("GIT_LITERAL_PATHSPECS", "0");
        self.start(command, arguments, None)
    }

    /// Runs what would open the editor for a message, and answers with this one. Only once: the
    /// messages after it stay as they are.
    pub fn run_with_message<S: AsRef<OsStr>>(
        &mut self,
        arguments: impl IntoIterator<Item = S>,
        message: &str,
    ) -> Result<Vec<u8>, GitError> {
        let folder = tempfile::tempdir()?;
        let file = folder.path().join("message");
        std::fs::write(&file, message)?;
        let file = quoted(&file.to_string_lossy());
        let mut command = self.repository.command();
        // Git adds the file that it wants to be edited at the end.
        let editor = format!("answer() {{ [ ! -e {file} ] || mv -f -- {file} \"$1\"; }}; answer");
        command.env("GIT_EDITOR", editor);
        // A line of the user may start with `#`.
        command.args(["-c", "commit.cleanup=whitespace"]);
        let result = self.start(command, arguments, None);
        if let Some(command) = self.commands.last_mut() {
            command.input = Some(start_of(message.as_bytes()));
        }
        result
    }

    /// Runs with this in the standard input.
    pub fn run_with<S: AsRef<OsStr>>(
        &mut self,
        arguments: impl IntoIterator<Item = S>,
        input: &[u8],
    ) -> Result<Vec<u8>, GitError> {
        self.start(self.repository.command(), arguments, Some(input))
    }

    fn start<S: AsRef<OsStr>>(
        &mut self,
        mut command: std::process::Command,
        arguments: impl IntoIterator<Item = S>,
        input: Option<&[u8]>,
    ) -> Result<Vec<u8>, GitError> {
        command.args(arguments);
        self.commands.push(Command { input: input.map(start_of), ..Command::from(&command) });
        self.repository.finish(command, input.unwrap_or_default()).map_err(|error| match error {
            GitError::Failed(text) => failed(text),
            error => error,
        })
    }
}

/// What Git said when it could not do it.
pub(super) fn failed(text: String) -> GitError {
    // Such as `index.lock`. The name is the same in every language.
    if text.contains(".lock'") { GitError::Busy(text) } else { GitError::Failed(text) }
}

/// Without the advice for who is in a terminal.
fn without_hints(text: &str) -> String {
    let is_hint = |line: &&str| line.starts_with("hint:") || line.starts_with("dica:");
    let lines: Vec<_> = text.lines().filter(|line| !is_hint(line)).collect();
    lines.join("\n").trim().to_owned()
}

fn start_of(input: &[u8]) -> String {
    let start = &input[..input.len().min(MOST_INPUT)];
    let mut text = String::from_utf8_lossy(start).trim_end_matches('\0').replace('\0', "\n");
    if start.len() < input.len() {
        text.push_str("\n[...]");
    }
    text
}

/// As a shell would need it.
fn quoted(text: &str) -> String {
    let is_plain = |it: char| it.is_ascii_alphanumeric() || "-_./=:@{}^~,+%".contains(it);
    if !text.is_empty() && text.chars().all(is_plain) {
        return text.to_owned();
    }
    format!("'{}'", text.replace('\'', r"'\''"))
}

#[cfg(test)]
mod tests {
    use super::quoted;

    #[test]
    fn quotes_only_what_needs_it() {
        assert_eq!(quoted("--format=%H"), "--format=%H");
        assert_eq!(quoted("olá d'água.txt"), r"'olá d'\''água.txt'");
        assert_eq!(quoted(""), "''");
    }
}
