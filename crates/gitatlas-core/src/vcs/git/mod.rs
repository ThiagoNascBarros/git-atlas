//! Git, always through the `git` program installed on the system.

mod version;

pub use version::{GitVersion, MIN_SUPPORTED};

use std::{ffi::OsString, io, process::Command};

#[derive(Debug, thiserror::Error)]
pub enum GitError {
    #[error("git was not found")]
    NotFound,
    #[error("git could not run: {0}")]
    Io(io::Error),
    #[error("git answered something unexpected: {0}")]
    Unexpected(String),
}

/// The `git` program.
#[derive(Debug, Clone)]
pub struct Git {
    program: OsString,
}

impl Default for Git {
    fn default() -> Self {
        Self::new("git")
    }
}

impl Git {
    pub fn new(program: impl Into<OsString>) -> Self {
        Self { program: program.into() }
    }

    /// Runs `git version`. Blocks: never call it on the interface's thread.
    pub fn version(&self) -> Result<GitVersion, GitError> {
        let output = Command::new(&self.program).arg("version").output().map_err(|error| {
            match error.kind() {
                io::ErrorKind::NotFound => GitError::NotFound,
                _ => GitError::Io(error),
            }
        })?;
        let text = String::from_utf8_lossy(&output.stdout);
        GitVersion::parse(&text).ok_or_else(|| GitError::Unexpected(text.trim().to_owned()))
    }
}

#[cfg(test)]
mod tests {
    use super::{Git, GitError};

    #[test]
    fn a_missing_program_is_its_own_error() {
        let git = Git::new("/nowhere/git");
        assert!(matches!(git.version(), Err(GitError::NotFound)));
    }

    #[test]
    fn a_program_that_is_not_git_is_refused() {
        assert!(matches!(Git::new("echo").version(), Err(GitError::Unexpected(_))));
    }

    #[test]
    fn reads_the_installed_git() {
        assert!(Git::default().version().unwrap().major >= 2);
    }
}
