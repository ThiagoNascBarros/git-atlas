use std::ffi::OsStr;

use serde::{Deserialize, Serialize};

use super::super::git::{GitError, Repository, check};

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
            line + " " + &quoted(&argument.to_string_lossy())
        });
        Self { line, input: None }
    }
}

/// Runs Git and remembers each command.
pub struct Runner<'a> {
    repository: &'a Repository,
    commands: Vec<Command>,
    /// How the last one ended.
    code: Option<i32>,
}

impl<'a> Runner<'a> {
    pub(super) fn new(repository: &'a Repository) -> Self {
        Self { repository, commands: Vec::new(), code: None }
    }

    pub(super) fn into_commands(self) -> Vec<Command> {
        self.commands
    }

    /// How the last command ended: Git uses 1 when it was told no, as by a hook, and 128 when it
    /// could not go on.
    pub(super) fn code(&self) -> Option<i32> {
        self.code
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
        let output = self.repository.answer(command, input.unwrap_or_default())?;
        self.code = output.status.code();
        check(Ok(output)).map_err(|error| match error {
            // Such as `index.lock`. The name is the same in every language.
            GitError::Failed(text) if text.contains(".lock'") => GitError::Busy(text),
            error => error,
        })
    }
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
