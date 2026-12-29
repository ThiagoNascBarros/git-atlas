//! Making a commit that is almost the same as another one, without touching any file.

use super::{
    super::git::{GitError, Repository},
    runner::Runner,
};

/// Who wrote a commit, and when. Who makes it again is someone else.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Author {
    pub name: String,
    pub email: String,
    /// As Git keeps it.
    pub date: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Rewritten {
    pub tree: String,
    pub parents: Vec<String>,
    pub author: Author,
    pub message: String,
}

impl Rewritten {
    pub fn read(repository: &Repository, commit: &str) -> Result<Self, GitError> {
        let format = "--format=%T%x00%P%x00%an%x00%ae%x00%ad%x00%B";
        let output =
            repository.run(["log", "--max-count=1", "--date=raw", format, commit, "--"])?;
        let text = String::from_utf8_lossy(&output);
        let fields: Vec<_> = text.splitn(6, '\0').collect();
        let [tree, parents, name, email, date, message] = fields[..] else {
            return Err(GitError::Unexpected(text.into_owned()));
        };
        Ok(Self {
            tree: tree.to_owned(),
            parents: parents.split_whitespace().map(str::to_owned).collect(),
            author: Author {
                name: name.to_owned(),
                email: email.to_owned(),
                // Without it, a date of the first years looks like a day of the calendar.
                date: format!("@{date}"),
            },
            message: message.trim_end().to_owned(),
        })
    }

    /// With what the user wrote, that their `commit-msg` hook may refuse or change.
    pub fn with_message(self, runner: &mut Runner<'_>, message: &str) -> Result<Self, GitError> {
        let mut message = message.trim().to_owned();
        if !message.is_empty() {
            message = runner.check_message(&message)?.trim().to_owned();
        }
        match message.is_empty() {
            true => Err(GitError::NoTitle),
            false => Ok(Self { message, ..self }),
        }
    }

    /// Makes the commit, that no branch has yet, and returns its hash.
    pub fn write(&self, runner: &mut Runner<'_>) -> Result<String, GitError> {
        let mut arguments = vec!["commit-tree"];
        // It does not look at the configuration by itself.
        let signs = ["config", "--type=bool", "commit.gpgSign"];
        if runner.repository().run(signs).is_ok_and(|it| it.starts_with(b"true")) {
            arguments.push("-S");
        }
        arguments.push(&self.tree);
        arguments.extend(self.parents.iter().flat_map(|parent| ["-p", parent.as_str()]));
        let message = format!("{}\n", self.message);
        let result = runner.run_as(&self.author, arguments, message.as_bytes());
        match result {
            Ok(output) => Ok(String::from_utf8_lossy(&output).trim().to_owned()),
            // Git answers in the language of the system, so the reason comes from asking again.
            Err(_) if runner.repository().run(["var", "GIT_COMMITTER_IDENT"]).is_err() => {
                Err(GitError::IdentityMissing)
            }
            Err(error) => Err(error),
        }
    }
}
