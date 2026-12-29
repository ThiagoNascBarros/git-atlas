use std::{ffi::OsStr, path::Path};

use serde::{Deserialize, Serialize};

use super::{
    super::git::{GitError, Repository},
    rebase::newest_stash,
    rewrite::Author,
};

/// The journal keeps the start of what a command reads. The rest would only fill the disk.
const MOST_INPUT: usize = 4_000;

const STASH_LEFT: &str = "Suas alterações locais não couberam de volta sem conflitos. Há uma cópia \
                          delas em um stash.";

/// One command, as someone could type it in the folder of the repository.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Command {
    pub line: String,
    /// What it read from its input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<String>,
}

/// Runs Git and remembers each command.
pub struct Runner<'a> {
    repository: &'a Repository,
    commands: Vec<Command>,
    /// Why Git stopped, when it left something halfway, or something to know when it did not.
    notice: Option<String>,
}

impl<'a> Runner<'a> {
    pub(super) fn new(repository: &'a Repository) -> Self {
        Self { repository, commands: Vec::new(), notice: None }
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
        let (before, stash) = (place(repository)?, newest_stash(repository));
        let error = match act(self) {
            Ok(()) => {
                // The changes that a rebase puts away come back by themselves, unless they conflict.
                let is_left = newest_stash(repository) != stash;
                self.notice = is_left.then(|| STASH_LEFT.to_owned());
                return Ok(());
            }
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
        let mut command = self.repository.command();
        // A line of the user may start with `#`.
        command.args(["-c", "commit.cleanup=whitespace"]);
        self.start_editing(command, "GIT_EDITOR", arguments, message)
    }

    /// Runs a rebase that does these steps.
    pub fn run_with_steps<S: AsRef<OsStr>>(
        &mut self,
        arguments: impl IntoIterator<Item = S>,
        steps: &str,
    ) -> Result<Vec<u8>, GitError> {
        self.start_editing(self.repository.command(), "GIT_SEQUENCE_EDITOR", arguments, steps)
    }

    /// Answers with this text, once, in place of the editor in this variable.
    fn start_editing<S: AsRef<OsStr>>(
        &mut self,
        mut command: std::process::Command,
        editor: &str,
        arguments: impl IntoIterator<Item = S>,
        text: &str,
    ) -> Result<Vec<u8>, GitError> {
        let folder = tempfile::tempdir()?;
        let file = folder.path().join("text");
        std::fs::write(&file, text)?;
        let file = quoted(&file.to_string_lossy());
        // Git adds the file that it wants to be edited at the end.
        let answer = format!("answer() {{ [ ! -e {file} ] || mv -f -- {file} \"$1\"; }}; answer");
        command.env(editor, answer);
        let result = self.start(command, arguments, None);
        if let Some(command) = self.commands.last_mut() {
            command.input = Some(start_of(text.as_bytes()));
        }
        result
    }

    /// Runs as if this person was doing it, with this in the standard input.
    pub(super) fn run_as<S: AsRef<OsStr>>(
        &mut self,
        author: &Author,
        arguments: impl IntoIterator<Item = S>,
        input: &[u8],
    ) -> Result<Vec<u8>, GitError> {
        let mut command = self.repository.command();
        command
            .env("GIT_AUTHOR_NAME", &author.name)
            .env("GIT_AUTHOR_EMAIL", &author.email)
            .env("GIT_AUTHOR_DATE", &author.date);
        self.start(command, arguments, Some(input))
    }

    /// Runs with another index, to make a tree without touching the one of the user.
    pub(super) fn run_in_index<S: AsRef<OsStr>>(
        &mut self,
        index: &Path,
        arguments: impl IntoIterator<Item = S>,
        input: &[u8],
    ) -> Result<Vec<u8>, GitError> {
        let mut command = self.repository.command();
        command.env("GIT_INDEX_FILE", index);
        self.start(command, arguments, Some(input))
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
        let line = command.get_args().fold("git".to_owned(), |line, argument| {
            line + " " + &quoted(&argument.to_string_lossy())
        });
        self.commands.push(Command { line, input: input.map(start_of) });
        let result = self.repository.finish(command, input.unwrap_or_default());
        result.map_err(|error| match error {
            // Such as `index.lock`. The name is the same in every language.
            GitError::Failed(text) if text.contains(".lock'") => GitError::Busy(text),
            error => error,
        })
    }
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
